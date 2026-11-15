//! Where a store's files are, and loading its records.
//!
//! A repository has one store: the `epistem/` directory at its root, with artifacts
//! under `epistem/.artifacts/` and the generated block in the root `AGENTS.md`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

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

/// The store of one repository.
#[derive(Debug)]
pub(crate) struct Store {
    root: PathBuf,
}

impl Store {
    /// The store of the repository whose root is `root`.
    pub(crate) fn at(root: PathBuf) -> Self {
        Self { root }
    }

    /// Finds the store of the git work tree that contains `dir`.
    pub(crate) fn discover(dir: &Path) -> Result<Self, Error> {
        Ok(Self {
            root: git::toplevel(dir)?,
        })
    }

    /// The repository root.
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn dir(&self) -> PathBuf {
        self.root.join(STORE_DIR)
    }

    pub(crate) fn agents_path(&self) -> PathBuf {
        self.root.join(AGENTS_FILE)
    }

    pub(crate) fn record_path(&self, id: &str) -> PathBuf {
        self.dir().join(format!("{id}.{RECORD_EXTENSION}"))
    }

    /// The text of the record `id`. Fails when there is no such record.
    pub(crate) fn read(&self, id: &str) -> Result<String, Error> {
        let path = self.record_path(id);
        match fs::read_to_string(&path) {
            Ok(text) => Ok(text),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Err(Error::Invalid(format!(
                "no record `{id}`: `epistem list` shows the records"
            ))),
            Err(source) => Err(Error::Read { path, source }),
        }
    }

    /// Replaces the text of the record `id`.
    pub(crate) fn write(&self, id: &str, text: &str) -> Result<(), Error> {
        let path = self.record_path(id);
        fs::write(&path, text).map_err(|source| Error::Write { path, source })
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
                    let relative = path.strip_prefix(&self.root).unwrap_or(&path);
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

/// `path` without the record extension. Sorted by this key, record paths come in record
/// id order, which is the order [`Store::load`] returns records in.
pub(crate) fn id_order(path: &str) -> &str {
    path.strip_suffix(RECORD_EXTENSION)
        .and_then(|rest| rest.strip_suffix('.'))
        .unwrap_or(path)
}

/// A record file as found on disk.
#[derive(Debug)]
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
        let bytes = fs::read(path).map_err(|source| Error::Read {
            path: path.to_path_buf(),
            source,
        })?;
        let file_id = path
            .file_stem()
            .map_or_default(|stem| stem.to_string_lossy().into_owned());
        Ok(Self::from_bytes(file_id, &bytes))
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
mod tests {
    use super::*;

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
            fs::write(store.record_path(id), "").unwrap();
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
            fs::write(store.record_path(id), "").unwrap();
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
