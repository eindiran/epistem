//! Where a store's files are, and loading its records.
//!
//! A repository has one store: the `epistem/` directory at its root, with artifacts
//! under `epistem/.artifacts/` and the generated block in the root `AGENTS.md`.

use std::fs;
use std::io::{self, Write as _};
use std::path::{Component, Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use crate::error::Error;
use crate::git;
use crate::record::{self, Parsed};

/// The store directory, relative to the repository root.
pub(crate) const STORE_DIR: &str = "epistem";
/// The artifact directory, relative to the store directory. The dot keeps `rg` and `fd`
/// from returning binaries.
pub(crate) const ARTIFACTS_DIR: &str = ".artifacts";
/// The file that holds the generated block, relative to the repository root.
pub(crate) const AGENTS_FILE: &str = "AGENTS.md";

const RECORD_EXTENSION: &str = "md";

#[derive(Debug)]
pub(crate) struct Store {
    root: PathBuf,
}

/// The store's lock, held from before a command reads what it will change until it has
/// written it back. Dropping it releases the lock.
#[derive(Debug)]
pub(crate) struct Lock {
    _file: fs::File,
}

/// The name of the lock file in the repository's git directory. It is not in the work
/// tree, so it is never committed and never shows as untracked.
const LOCK_FILE: &str = "epistem.lock";

/// Environment variable holding the number of seconds a command waits for the lock
/// before it gives up.
pub(crate) const LOCK_TIMEOUT_ENV: &str = "EPISTEM_LOCK_TIMEOUT";
/// The wait when [`LOCK_TIMEOUT_ENV`] is not set. Every command holds the lock for well
/// under a second, except `epistem init` while git-annex sets up a clone.
const LOCK_TIMEOUT_SECS: u64 = 30;
/// How long a command waits before it says what it is waiting for.
const LOCK_NOTICE: Duration = Duration::from_secs(2);
const LOCK_POLL: Duration = Duration::from_millis(50);

/// The longest wait for the lock, from the value of [`LOCK_TIMEOUT_ENV`].
fn lock_timeout(value: Option<&str>) -> Result<Duration, Error> {
    let Some(text) = value else {
        return Ok(Duration::from_secs(LOCK_TIMEOUT_SECS));
    };
    text.trim().parse().map(Duration::from_secs).map_err(|_| {
        Error::Invalid(format!(
            "`{LOCK_TIMEOUT_ENV}` is `{text}`, which is not a whole number of seconds"
        ))
    })
}

/// The start and the end of the name of the temporary file that [`replace_file`] writes
/// beside its target.
const TEMPORARY_PREFIX: &str = ".epistem-";
const TEMPORARY_SUFFIX: &str = ".tmp";

/// Whether `name` is the name of a temporary file of [`replace_file`]. One that outlives
/// its command was left by a command that was killed between writing and renaming.
pub(crate) fn is_temporary_name(name: &str) -> bool {
    name.len() > TEMPORARY_PREFIX.len() + TEMPORARY_SUFFIX.len()
        && name.starts_with(TEMPORARY_PREFIX)
        && name.ends_with(TEMPORARY_SUFFIX)
}

/// The glob that matches the temporary files of [`replace_file`] in the directory
/// `dir`, which is relative to the repository root and empty for the root itself.
pub(crate) fn temporary_glob(dir: &str) -> String {
    let separator = if dir.is_empty() { "" } else { "/" };
    format!("{dir}{separator}{TEMPORARY_PREFIX}*{TEMPORARY_SUFFIX}")
}

/// Fails when the file at `path` exists and must not be written: this process may not
/// open it for writing, or it has no write permission for anyone. The second case is
/// tested apart because the first does not stop the superuser.
pub(crate) fn require_writable(path: &Path) -> Result<(), Error> {
    let write_error = |source| Error::Write {
        path: path.to_path_buf(),
        source,
    };
    let Ok(metadata) = fs::metadata(path) else {
        return Ok(());
    };
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .map_err(write_error)?;
    if metadata.permissions().readonly() {
        return Err(write_error(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the file is read-only",
        )));
    }
    Ok(())
}

/// The path, relative to `root`, that the symbolic link at `path` under `root` names.
/// `None` when no link is there, and for a target that is absolute, leaves `root`, or is
/// not UTF-8.
pub(crate) fn link_target(root: &Path, path: &str) -> Option<String> {
    let target = fs::read_link(root.join(path)).ok()?;
    let mut parts: Vec<String> = Path::new(path)
        .parent()?
        .components()
        .map(|part| part.as_os_str().to_str().map(str::to_owned))
        .collect::<Option<_>>()?;
    for part in target.components() {
        match part {
            Component::Normal(name) => parts.push(name.to_str()?.to_owned()),
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(parts.join("/"))
}

fn no_record(id: &str) -> Error {
    Error::Invalid(format!(
        "no record `{id}`: `epistem list` shows the records"
    ))
}

/// Replaces the content of the file at `path` in one step, or creates the file.
///
/// The new content goes to a temporary file beside the old one, which is then renamed
/// over it, so another process never reads half a file and a failed write leaves the old
/// content. The file keeps its permissions. A symbolic link is followed, so the file it
/// names is replaced and the link stays. A hard link is not: the other names of the file
/// keep the old content.
///
/// Fails, and writes nothing, for a file that [`require_writable`] refuses. A rename
/// needs write permission on the directory alone, so without that test a file that was
/// made read-only would be replaced.
pub(crate) fn replace_file(path: &Path, text: &str) -> Result<(), Error> {
    let write_error = |source| Error::Write {
        path: path.to_path_buf(),
        source,
    };
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let metadata = fs::metadata(&target).ok();
    if metadata.is_none() && fs::symlink_metadata(&target).is_ok() {
        // A symbolic link to a file that does not exist yet. Writing through it makes
        // that file, where a rename would put a file in place of the link.
        return fs::write(&target, text).map_err(write_error);
    }
    if metadata.is_some() {
        require_writable(&target).map_err(|error| match error {
            // Named as the caller named it, which may be through a symbolic link.
            Error::Write { source, .. } => write_error(source),
            other => other,
        })?;
    }
    let dir = target.parent().unwrap_or(Path::new("."));
    let mut temporary = temporary_in(dir, metadata.is_none()).map_err(write_error)?;
    temporary.write_all(text.as_bytes()).map_err(write_error)?;
    if let Some(metadata) = metadata {
        fs::set_permissions(temporary.path(), metadata.permissions()).map_err(write_error)?;
    }
    temporary
        .persist(&target)
        .map_err(|err| write_error(err.error))?;
    Ok(())
}

/// A temporary file in `dir`, to be renamed to a file there. One that becomes a `new`
/// file gets the permissions that any new file gets, which the process's mask then
/// narrows. Otherwise it is private to its owner.
fn temporary_in(dir: &Path, new: bool) -> io::Result<tempfile::NamedTempFile> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(TEMPORARY_PREFIX).suffix(TEMPORARY_SUFFIX);
    #[cfg(unix)]
    if new {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o666));
    }
    builder.tempfile_in(dir)
}

/// Writes `text` as a new file at `path` and returns whether it did: a file that is
/// already there is left as it is. As with [`replace_file`], the file is there whole or
/// not at all, so a write that fails halfway leaves no empty or partial file.
pub(crate) fn create_file(path: &Path, text: &str) -> Result<bool, Error> {
    let write_error = |source| Error::Write {
        path: path.to_path_buf(),
        source,
    };
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut temporary = temporary_in(dir, true).map_err(write_error)?;
    temporary.write_all(text.as_bytes()).map_err(write_error)?;
    match temporary.persist_noclobber(path) {
        Ok(_) => Ok(true),
        Err(err) if err.error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(err) => Err(write_error(err.error)),
    }
}

impl Store {
    pub(crate) fn at(root: PathBuf) -> Self {
        Self { root }
    }

    /// Finds the store of the git work tree that contains `dir`.
    pub(crate) fn discover(dir: &Path) -> Result<Self, Error> {
        Ok(Self {
            root: git::toplevel(dir)?,
        })
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn dir(&self) -> PathBuf {
        self.root.join(STORE_DIR)
    }

    pub(crate) fn agents_path(&self) -> PathBuf {
        self.root.join(AGENTS_FILE)
    }

    /// The path of the record `id`.
    ///
    /// Fails when `id` is not a record id. An id comes from the command line, and one
    /// such as `../notes/post` would otherwise name a file outside the store. An id with
    /// an uppercase letter would open the lowercase record on a file system that ignores
    /// case.
    pub(crate) fn record_path(&self, id: &str) -> Result<PathBuf, Error> {
        if record::is_slug(id) {
            Ok(self.dir().join(format!("{id}.{RECORD_EXTENSION}")))
        } else {
            Err(no_record(id))
        }
    }

    pub(crate) fn has_record(&self, id: &str) -> bool {
        self.record_path(id).is_ok_and(|path| path.is_file())
    }

    /// Fails when there is no such record.
    pub(crate) fn read(&self, id: &str) -> Result<String, Error> {
        let path = self.record_path(id)?;
        match fs::read_to_string(&path) {
            Ok(text) => Ok(text),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Err(no_record(id)),
            Err(source) => Err(Error::Read { path, source }),
        }
    }

    /// Replaces the text of the record `id`. See [`replace_file`].
    pub(crate) fn write(&self, id: &str, text: &str) -> Result<(), Error> {
        replace_file(&self.record_path(id)?, text)
    }

    /// Takes the store's lock, waiting while another epistem process holds it.
    ///
    /// Every command that reads a record or the `AGENTS.md` block, changes it, and
    /// writes it back holds the lock for all three steps. Without it, two commands at
    /// once would each write back their own change and one would be lost. A command
    /// takes the lock once: taking it a second time from the same process would wait
    /// for itself.
    ///
    /// After [`LOCK_NOTICE`] the wait is announced on standard error, and after the
    /// limit of [`LOCK_TIMEOUT_ENV`] it fails. A command that waited in silence with no
    /// limit would look hung, and would hang whatever started it.
    pub(crate) fn lock(&self) -> Result<Lock, Error> {
        let limit = lock_timeout(std::env::var(LOCK_TIMEOUT_ENV).ok().as_deref())?;
        if let Some(lock) = self.lock_within(limit, true)? {
            return Ok(lock);
        }
        let path = git::git_path(&self.root, LOCK_FILE)?;
        Err(Error::Invalid(format!(
            "the lock {} was still held after {} seconds: if no other epistem command is running, run the command again",
            path.trim_prefix(&self.root).display(),
            limit.as_secs()
        )))
    }

    /// Takes the lock for a command that only reads, so that it does not read between
    /// the two writes of another command: a record, then the block that lists it.
    ///
    /// The command reads without the lock when another one still holds it after
    /// [`LOCK_NOTICE`], and where the lock file cannot be made, as in a repository that
    /// cannot be written. What it then reports is at worst what it reported before
    /// there was a lock to take.
    pub(crate) fn lock_to_read(&self) -> Option<Lock> {
        self.lock_within(LOCK_NOTICE, false).ok().flatten()
    }

    /// The lock, or `None` when another process still holds it after `limit`. With
    /// `announce`, a wait of [`LOCK_NOTICE`] is said on standard error.
    fn lock_within(&self, limit: Duration, announce: bool) -> Result<Option<Lock>, Error> {
        let path = git::git_path(&self.root, LOCK_FILE)?;
        let write_error = |source| Error::Write {
            path: path.clone(),
            source,
        };
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(write_error)?;
        let shown = path.trim_prefix(&self.root).display();
        let started = Instant::now();
        let mut announced = !announce;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Some(Lock { _file: file })),
                Err(fs::TryLockError::WouldBlock) => {}
                Err(fs::TryLockError::Error(source)) => return Err(write_error(source)),
            }
            let waited = started.elapsed();
            if waited >= limit {
                return Ok(None);
            }
            if !announced && waited >= LOCK_NOTICE {
                // Printed here and not returned, since it has to show while the command
                // still waits.
                eprintln!(
                    "epistem: waiting for another epistem command to finish: it holds the lock {shown}"
                );
                announced = true;
            }
            thread::sleep(LOCK_POLL);
        }
    }

    /// Every record file in the store, sorted by record id. A store directory that does
    /// not exist has no records. Only files directly in the store directory are records;
    /// [`Store::misplaced`] finds Markdown files further down.
    pub(crate) fn load(&self) -> Result<Vec<RecordFile>, Error> {
        let mut paths: Vec<PathBuf> = entries(&self.dir())?
            .into_iter()
            .map(|entry| entry.path())
            .filter(|path| has_record_extension(path) && path.is_file())
            .collect();
        // By the name without its extension. Whole file names would put `a.md` after
        // `a-b.md`, since `.` is after `-` in ASCII.
        paths.sort_by(|a, b| a.file_stem().cmp(&b.file_stem()));
        paths.iter().map(|path| RecordFile::read(path)).collect()
    }

    /// Temporary files of [`replace_file`] that are still beside `AGENTS.md` or beside
    /// the records, as sorted paths relative to the repository root.
    pub(crate) fn temporary_files(&self) -> Result<Vec<String>, Error> {
        let mut found = Vec::new();
        let places = [
            (self.root.clone(), String::new()),
            (self.dir(), format!("{STORE_DIR}/")),
        ];
        for (dir, prefix) in places {
            for entry in entries(&dir)? {
                let name = entry.file_name();
                if let Some(name) = name.to_str()
                    && is_temporary_name(name)
                {
                    found.push(format!("{prefix}{name}"));
                }
            }
        }
        found.sort();
        Ok(found)
    }

    /// Markdown files in a subdirectory of the store, as sorted paths relative to the
    /// repository root. They are not records, and nothing else reads them. The artifact
    /// directory is left out, and symbolic links are not followed.
    pub(crate) fn misplaced(&self) -> Result<Vec<String>, Error> {
        let mut found = Vec::new();
        let mut pending: Vec<PathBuf> = subdirectories(&self.dir())?
            .into_iter()
            .filter(|dir| dir.file_name().is_none_or(|name| name != ARTIFACTS_DIR))
            .collect();
        while let Some(dir) = pending.pop() {
            for entry in entries(&dir)? {
                let path = entry.path();
                let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
                if is_file && has_record_extension(&path) {
                    let relative = path.trim_prefix(&self.root);
                    found.push(relative.to_string_lossy().into_owned());
                }
            }
            pending.extend(subdirectories(&dir)?);
        }
        found.sort();
        Ok(found)
    }
}

fn has_record_extension(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == RECORD_EXTENSION)
}

/// The entries of `dir`, or none when it does not exist.
fn entries(dir: &Path) -> Result<Vec<fs::DirEntry>, Error> {
    let read_error = |source| Error::Read {
        path: dir.to_path_buf(),
        source,
    };
    match fs::read_dir(dir) {
        Ok(entries) => entries.collect::<Result<_, _>>().map_err(read_error),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(source) => Err(read_error(source)),
    }
}

/// The directories directly in `dir`. A symbolic link to a directory is not one.
fn subdirectories(dir: &Path) -> Result<Vec<PathBuf>, Error> {
    Ok(entries(dir)?
        .into_iter()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .collect())
}

/// The path of a record relative to the repository root, as messages and the index show
/// it.
pub(crate) fn record_rel_path(file_id: &str) -> String {
    format!("{STORE_DIR}/{file_id}.{RECORD_EXTENSION}")
}

/// The id of the record file at `path`, which is relative to the repository root: the
/// file name without its extension, for a file directly in the store directory that has
/// the record extension. `None` for any other path.
pub(crate) fn record_id(path: &str) -> Option<&str> {
    let name = path.strip_prefix(STORE_DIR)?.strip_prefix('/')?;
    let id = name.strip_suffix(RECORD_EXTENSION)?.strip_suffix('.')?;
    (!id.is_empty() && !id.contains('/')).then_some(id)
}

pub(crate) fn is_markdown(path: &str) -> bool {
    has_record_extension(Path::new(path))
}

/// Why a file whose name is not UTF-8 is not read as a record. Its id could not be
/// written in a `record` stem or in the index.
pub(crate) const NAME_NOT_UTF8: &str = "the file name is not valid UTF-8: rename the file";

/// `path` without the record extension. Sorted by this key, record paths come in record
/// id order, which is the order [`Store::load`] returns records in.
pub(crate) fn id_order(path: &str) -> &str {
    path.strip_suffix(RECORD_EXTENSION)
        .and_then(|rest| rest.strip_suffix('.'))
        .unwrap_or(path)
}

#[derive(Debug, Clone)]
pub(crate) struct RecordFile {
    /// The file name without its extension. This is the record's identity for the index
    /// and for `record` stems, whatever the `id` field says.
    pub(crate) file_id: String,
    /// The file's text, with invalid UTF-8 replaced.
    pub(crate) text: String,
    /// The file's size on disk.
    pub(crate) size_bytes: usize,
    /// The record, or why the file could not be read as one.
    pub(crate) parsed: Result<Parsed, String>,
}

impl RecordFile {
    fn read(path: &Path) -> Result<Self, Error> {
        let stem = path.file_stem().unwrap_or_default();
        let Some(file_id) = stem.to_str() else {
            return Ok(Self::misnamed(stem.to_string_lossy().into_owned()));
        };
        let bytes = fs::read(path).map_err(|source| Error::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Ok(Self::from_bytes(file_id.to_owned(), &bytes))
    }

    /// A record file whose name is not UTF-8. It is reported by its name and its content
    /// is not read. `file_id` is the name with the invalid bytes replaced.
    pub(crate) fn misnamed(file_id: String) -> Self {
        Self {
            file_id,
            text: String::new(),
            size_bytes: 0,
            parsed: Err(NAME_NOT_UTF8.to_owned()),
        }
    }

    pub(crate) fn from_bytes(file_id: String, bytes: &[u8]) -> Self {
        let (text, parsed) = match std::str::from_utf8(bytes) {
            Ok(text) => (text.to_owned(), record::parse(text, &file_id)),
            Err(_) => (
                String::from_utf8_lossy(bytes).into_owned(),
                Err("the file is not valid UTF-8".to_owned()),
            ),
        };
        Self {
            file_id,
            text,
            size_bytes: bytes.len(),
            parsed,
        }
    }

    pub(crate) fn rel_path(&self) -> String {
        record_rel_path(&self.file_id)
    }

    /// The record when its front matter could be read, even if it has issues.
    pub(crate) fn record(&self) -> Option<&record::Record> {
        self.parsed.as_ref().ok().map(|parsed| &parsed.record)
    }

    /// The record's stems, or none when its front matter could not be read.
    pub(crate) fn stems(&self) -> &[record::Stem] {
        self.record()
            .map_or_default(|record| record.stems.as_slice())
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::RecordFile;

    /// A record file with the front matter of a complete record, `stems` in it, and
    /// `body` below it.
    pub(crate) fn record(id: &str, topic: &str, stems: &str, body: &str) -> RecordFile {
        let text = format!(
            "+++\nid = \"{id}\"\ntopic = \"{topic}\"\nconfidence = \"low\"\nrecheck = \"c\"\n{stems}+++\n\n{body}\n"
        );
        RecordFile::from_bytes(id.to_owned(), text.as_bytes())
    }

    /// A record file with no stems.
    pub(crate) fn plain(id: &str) -> RecordFile {
        record(id, "a topic", "", "A claim.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_file_is_written_in_one_step_with_the_permissions_of_a_new_file() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("new.md");
        replace_file(&path, "content\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "content\n");
        // Nothing is left of the temporary file that was renamed.
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let plain = temp.path().join("plain.md");
            fs::write(&plain, "content\n").unwrap();
            let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode();
            assert_eq!(mode(&path), mode(&plain));

            // A link to a file that does not exist yet stays a link.
            let link = temp.path().join("link.md");
            std::os::unix::fs::symlink("target.md", &link).unwrap();
            replace_file(&link, "through\n").unwrap();
            assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
            assert_eq!(
                fs::read_to_string(temp.path().join("target.md")).unwrap(),
                "through\n"
            );
        }
    }

    #[test]
    fn a_file_is_created_whole_and_only_where_there_is_none() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("new.md");
        assert!(create_file(&path, "content\n").unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), "content\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let plain = temp.path().join("plain.md");
            fs::write(&plain, "content\n").unwrap();
            let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode();
            assert_eq!(mode(&path), mode(&plain));
            fs::remove_file(plain).unwrap();
        }

        // A file that is there is not written over, and neither is a link to nothing.
        assert!(!create_file(&path, "other\n").unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), "content\n");
        #[cfg(unix)]
        {
            let link = temp.path().join("link.md");
            std::os::unix::fs::symlink("target.md", &link).unwrap();
            assert!(!create_file(&link, "through\n").unwrap());
            assert!(!temp.path().join("target.md").exists());
            fs::remove_file(link).unwrap();
        }
        // Nothing is left of the temporary files.
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);

        let missing = temp.path().join("no-directory/new.md");
        assert!(matches!(
            create_file(&missing, "content\n"),
            Err(Error::Write { path, .. }) if path == missing
        ));
    }

    #[test]
    fn records_load_sorted_and_other_files_are_left_out() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store {
            root: temp.path().to_path_buf(),
        };
        assert!(store.load().unwrap().is_empty(), "no store directory yet");

        fs::create_dir_all(store.dir().join(ARTIFACTS_DIR)).unwrap();
        // Directory order differs between filesystems, so many names are used to make an
        // unsorted listing likely.
        let ids = [
            "tango", "delta", "kilo", "alpha", "sierra", "mike", "zulu", "bravo", "quebec", "golf",
            "x-ray", "echo", "lima", "oscar", "hotel", "victor",
        ];
        for id in ids {
            fs::write(store.record_path(id).unwrap(), "").unwrap();
        }
        fs::write(store.dir().join("notes.txt"), "").unwrap();
        fs::create_dir(store.dir().join("nested.md")).unwrap();
        fs::write(store.dir().join(ARTIFACTS_DIR).join("hidden.md"), "").unwrap();

        let loaded: Vec<String> = store
            .load()
            .unwrap()
            .into_iter()
            .map(|file| file.file_id)
            .collect();
        let mut expected = ids.map(str::to_owned);
        expected.sort();
        assert_eq!(loaded, expected);
    }

    #[test]
    fn a_record_loads_before_one_whose_id_extends_it() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store {
            root: temp.path().to_path_buf(),
        };
        fs::create_dir_all(store.dir()).unwrap();
        // With the extension, `annex.md` would sort after `annex-linux.md`: `.` is after
        // `-` in ASCII.
        let in_id_order = ["annex", "annex-linux", "annex-switches", "annexed"];
        for id in in_id_order.iter().rev() {
            fs::write(store.record_path(id).unwrap(), "").unwrap();
        }
        let loaded: Vec<String> = store
            .load()
            .unwrap()
            .into_iter()
            .map(|file| file.file_id)
            .collect();
        assert_eq!(loaded, in_id_order);
    }

    #[test]
    fn only_a_record_id_gives_a_path() {
        let store = Store::at(PathBuf::from("/repo"));
        assert_eq!(
            store.record_path("batch-limit").unwrap(),
            PathBuf::from("/repo/epistem/batch-limit.md")
        );
        for not_an_id in ["../content/post", "R", "a/b", "", ".", "a.md", "a b"] {
            let err = store.record_path(not_an_id).unwrap_err();
            assert_eq!(
                err.to_string(),
                format!("no record `{not_an_id}`: `epistem list` shows the records")
            );
            assert!(!store.has_record(not_an_id));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_names_a_path_inside_the_repository_or_nothing() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("docs/sub")).unwrap();
        let cases = [
            ("AGENTS.md", "CLAUDE.md", Some("CLAUDE.md")),
            ("docs/a.md", "../CLAUDE.md", Some("CLAUDE.md")),
            ("docs/sub/b.md", "./../c.md", Some("docs/c.md")),
            ("docs/out.md", "../../elsewhere.md", None),
            ("docs/abs.md", "/etc/hosts", None),
        ];
        for (link, target, expected) in cases {
            symlink(target, root.join(link)).unwrap();
            assert_eq!(link_target(root, link).as_deref(), expected, "{link}");
        }
        fs::write(root.join("plain.md"), "text\n").unwrap();
        assert_eq!(link_target(root, "plain.md"), None);
        assert_eq!(link_target(root, "missing.md"), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_file_is_replaced_whole_and_keeps_its_mode_and_its_link() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("r.md");
        // A file that is not there yet is created.
        replace_file(&file, "first\n").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "first\n");

        fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
        let link = temp.path().join("link.md");
        std::os::unix::fs::symlink("r.md", &link).unwrap();
        replace_file(&link, "second\n").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "second\n");
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o640
        );
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        // Nothing is left beside the file.
        let names: Vec<_> = fs::read_dir(temp.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_must_not_be_written_is_not_replaced() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("r.md");
        // A file that is not there may be created.
        require_writable(&file).unwrap();
        fs::write(&file, "kept\n").unwrap();
        require_writable(&file).unwrap();

        fs::set_permissions(&file, fs::Permissions::from_mode(0o444)).unwrap();
        let link = temp.path().join("link.md");
        std::os::unix::fs::symlink("r.md", &link).unwrap();
        for path in [&file, &link] {
            let refused = replace_file(path, "replaced\n").unwrap_err();
            assert_eq!(
                refused.to_string(),
                format!("cannot write {}", path.display())
            );
        }
        assert_eq!(fs::read_to_string(&file).unwrap(), "kept\n");
        let names: Vec<_> = fs::read_dir(temp.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names.len(), 2, "no temporary file is left: {names:?}");
    }

    #[test]
    fn the_lock_wait_is_a_whole_number_of_seconds() {
        assert_eq!(lock_timeout(None).unwrap(), Duration::from_secs(30));
        assert_eq!(lock_timeout(Some("3")).unwrap(), Duration::from_secs(3));
        assert_eq!(lock_timeout(Some("0")).unwrap(), Duration::ZERO);
        for not_seconds in ["", "soon", "1.5", "-1"] {
            assert_eq!(
                lock_timeout(Some(not_seconds)).unwrap_err().to_string(),
                format!(
                    "`EPISTEM_LOCK_TIMEOUT` is `{not_seconds}`, which is not a whole number of seconds"
                )
            );
        }
    }

    #[test]
    fn temporary_files_are_known_by_their_names() {
        for temporary in [".epistem-abc123.tmp", ".epistem-x.tmp"] {
            assert!(is_temporary_name(temporary), "{temporary}");
        }
        for other in [
            ".epistem-.tmp",
            "epistem-abc.tmp",
            ".epistem-abc.md",
            "r.md",
        ] {
            assert!(!is_temporary_name(other), "{other}");
        }
        assert_eq!(temporary_glob(""), ".epistem-*.tmp");
        assert_eq!(temporary_glob("epistem"), "epistem/.epistem-*.tmp");
    }

    #[test]
    fn only_a_file_directly_in_the_store_has_a_record_id() {
        assert_eq!(record_id("epistem/batch-limit.md"), Some("batch-limit"));
        for not_a_record in [
            "epistem/sub/hidden.md",
            "epistem/notes.txt",
            "epistem/.md",
            "docs/batch-limit.md",
            "epistemology/r.md",
            "AGENTS.md",
        ] {
            assert_eq!(record_id(not_a_record), None, "{not_a_record}");
        }
        assert!(is_markdown("epistem/sub/hidden.md"));
        assert!(!is_markdown("epistem/sub/notes.txt"));
    }

    #[cfg(unix)]
    #[test]
    fn a_file_whose_name_is_not_utf8_is_kept_with_a_reason_and_is_not_read() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        // The file does not exist, and macOS could not create it: the name alone decides.
        let path = Path::new("/repo/epistem").join(OsStr::from_bytes(b"bad\xff.md"));
        let file = RecordFile::read(&path).unwrap();
        assert_eq!(file.file_id, "bad\u{fffd}");
        assert_eq!(
            file.parsed,
            Err("the file name is not valid UTF-8: rename the file".to_owned())
        );
        assert_eq!(file.rel_path(), "epistem/bad\u{fffd}.md");
    }

    #[test]
    fn id_order_drops_only_the_record_extension() {
        assert_eq!(id_order("epistem/annex.md"), "epistem/annex");
        assert_eq!(id_order("epistem"), "epistem");
        assert_eq!(id_order("epistem/amd"), "epistem/amd");
        assert_eq!(
            id_order("epistem/.artifacts/annex/capture.bin"),
            "epistem/.artifacts/annex/capture.bin"
        );
    }

    #[test]
    fn markdown_files_in_subdirectories_are_found_as_misplaced() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store {
            root: temp.path().to_path_buf(),
        };
        assert_eq!(store.misplaced().unwrap(), Vec::<String>::new());

        let write = |path: &str| {
            let full = temp.path().join(path);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, "").unwrap();
        };
        write("epistem/in-place.md");
        write("epistem/sub/hidden.md");
        write("epistem/sub/deeper/buried.md");
        write("epistem/sub/notes.txt");
        write("epistem/.artifacts/in-place/readme.md");
        write("docs/elsewhere.md");
        assert_eq!(
            store.misplaced().unwrap(),
            ["epistem/sub/deeper/buried.md", "epistem/sub/hidden.md"]
        );
    }

    #[test]
    fn a_file_that_is_not_utf8_is_kept_with_a_reason() {
        let file = RecordFile::from_bytes("r".to_owned(), b"+++\nid = \"\xff\"\n+++\n");
        assert_eq!(file.parsed, Err("the file is not valid UTF-8".to_owned()));
        // The size on disk. The text is longer, since the invalid byte is replaced by a
        // three-byte character.
        assert_eq!(file.size_bytes, 17);
        assert_eq!(file.text.len(), 19);
    }
}
