//! `epistem artifact add` and `epistem artifact get`. An artifact is stored as
//! `epistem/.artifacts/<record-id>/<file>`, annexed and locked. A stem of another record
//! cites it at that path, so a file that several records cite is stored once.
//!
//! Also what `epistem check` reports about artifacts and the git-annex they need.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use jiff::civil::Date;

use crate::annex::{self, Availability};
use crate::content;
use crate::edit::{self, Change};
use crate::error::Error;
use crate::finding::{Check, Finding};
use crate::git;
use crate::layout::{ARTIFACTS_DIR, STORE_DIR};
use crate::record::is_slug;
use crate::state::sha256_hex;
use crate::stem;
use crate::store::{RecordFile, Store, record_rel_path};

fn invalid(message: String) -> Error {
    Error::Invalid(message)
}

/// `path` made absolute against the current directory, with its directory resolved and
/// its last component left alone. The last component of an annexed file is a symbolic
/// link into `.git/annex`, which must not be followed here.
fn absolute(path: &Path) -> Result<PathBuf, Error> {
    let read_error = |source| Error::Read {
        path: path.to_path_buf(),
        source,
    };
    let joined = std::env::current_dir().map_err(read_error)?.join(path);
    let name = joined
        .file_name()
        .ok_or_else(|| invalid(format!("{} does not name a file", path.display())))?;
    let parent = joined.parent().unwrap_or(&joined);
    Ok(parent.canonicalize().map_err(read_error)?.join(name))
}

/// The components of `path` as text, or `None` when one is not a plain UTF-8 name.
fn names(path: &Path) -> Option<Vec<&str>> {
    path.components()
        .map(|component| match component {
            Component::Normal(name) => name.to_str(),
            _ => None,
        })
        .collect()
}

fn artifacts_dir(store: &Store) -> PathBuf {
    store.dir().join(ARTIFACTS_DIR)
}

/// Fails unless this clone can annex a file under a dot directory.
fn require_store(store: &Store) -> Result<(), Error> {
    let root = store.root();
    annex::require(root)?;
    if !annex::is_initialized(root)? {
        return Err(invalid(
            "git-annex is not initialized in this repository: run `epistem init`".to_owned(),
        ));
    }
    if !annex::dotfiles_enabled(root)? {
        return Err(invalid(
            "annex.dotfiles is not set to true, so git-annex would add the file to git as an ordinary blob: run `epistem init`"
                .to_owned(),
        ));
    }
    Ok(())
}

/// Whether the git-annex key `key` names the content `bytes`. A key of the backend that
/// `epistem artifact add` uses is `SHA256E-s<size>--<digest>` with an optional file
/// extension.
fn key_names(key: &str, bytes: &[u8]) -> bool {
    let Some((size, digest)) = key
        .strip_prefix("SHA256E-s")
        .and_then(|rest| rest.split_once("--"))
    else {
        return false;
    };
    let digest = digest.split('.').next().unwrap_or_default();
    size.parse() == Ok(bytes.len()) && digest == sha256_hex(bytes)
}

struct Place {
    /// The record whose directory holds the file.
    record_id: String,
    /// The artifact's path relative to the store directory, as a stem cites it.
    artifact: String,
    /// The artifact's path relative to the repository root.
    rel_path: String,
    destination: PathBuf,
    /// Whether the file comes from outside the store and has to be copied in.
    copied: bool,
}

/// A file under the artifact directory stays where it is, under the record that its
/// directory names, whichever record `record` is.
fn place(store: &Store, file: &Path, source: &Path, record: Option<&str>) -> Result<Place, Error> {
    let artifacts = artifacts_dir(store);
    let (record_id, name, copied) = if let Ok(inside) = source.strip_prefix(&artifacts) {
        let [in_place_record, name] = names(inside).unwrap_or_default()[..] else {
            return Err(invalid(format!(
                "{} is not at {STORE_DIR}/{ARTIFACTS_DIR}/<record-id>/<file>",
                file.display()
            )));
        };
        (in_place_record.to_owned(), name.to_owned(), false)
    } else {
        let record = record.ok_or_else(|| {
            invalid("--record <id> is required for a file outside the store".to_owned())
        })?;
        let name = source
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| invalid(format!("{} is not a UTF-8 file name", file.display())))?;
        (record.to_owned(), name.to_owned(), true)
    };
    if !is_slug(&record_id) {
        return Err(invalid(format!("`{record_id}` is not a valid record id")));
    }
    let artifact = format!("{ARTIFACTS_DIR}/{record_id}/{name}");
    Ok(Place {
        rel_path: format!("{STORE_DIR}/{artifact}"),
        destination: artifacts.join(&record_id).join(&name),
        record_id,
        artifact,
        copied,
    })
}

/// Puts the file at `source` in its place as a locked annexed file and returns its key.
/// A file with the same content that is already there is left as it is.
fn annex_at(store: &Store, source: &Path, place: &Place) -> Result<String, Error> {
    let Place {
        rel_path,
        destination,
        copied,
        ..
    } = place;
    if *copied && fs::symlink_metadata(destination).is_ok() {
        let bytes = fs::read(source).map_err(|source_err| Error::Read {
            path: source.to_path_buf(),
            source: source_err,
        })?;
        return match annex::lookup_key(store.root(), rel_path) {
            Ok(key) if key_names(&key, &bytes) => Ok(key),
            _ => Err(invalid(format!(
                "{rel_path} already exists with other content: remove it or add the file under another name"
            ))),
        };
    }
    if *copied {
        let write_error = |source| Error::Write {
            path: destination.clone(),
            source,
        };
        if let Some(dir) = destination.parent() {
            fs::create_dir_all(dir).map_err(write_error)?;
        }
        fs::copy(source, destination).map_err(write_error)?;
    }
    annex::add(store.root(), rel_path).inspect_err(|_| {
        if *copied {
            // The copy is not an artifact until it is annexed. If removing it fails
            // too, the error from git-annex is the one to report.
            let _ = fs::remove_file(destination);
        }
    })
}

/// The text of the record `id`. Fails when it has no stem `number`.
fn with_stem(store: &Store, id: &str, number: usize) -> Result<String, Error> {
    let (text, parsed) = stem::load(store, id)?;
    if number == 0 || number > parsed.record.stems.len() {
        return Err(invalid(format!(
            "{} has no stem {number}",
            record_rel_path(id)
        )));
    }
    Ok(text)
}

/// With `stem_number`, also writes the `artifact` and `key` lines into that stem of
/// `record`. For a file already at `.artifacts/<record-id>/<file>`, `record` may be
/// omitted, and may be another record, whose stem then cites the file where it is.
/// Adding the same content to the same place again changes nothing and prints the same
/// lines.
pub(crate) fn add(
    store: &Store,
    file: &Path,
    record: Option<&str>,
    stem_number: Option<usize>,
    today: Date,
    out: &mut dyn Write,
) -> Result<(), Error> {
    require_store(store)?;
    // `epistem check` names an artifact by its path from the repository root, which is
    // not where the command has to be run.
    let from_root = store.root().join(file);
    let source = match absolute(file) {
        Ok(source) if fs::symlink_metadata(&source).is_ok() => source,
        _ if file.is_relative() && fs::symlink_metadata(&from_root).is_ok() => {
            absolute(&from_root)?
        }
        from_here => from_here?,
    };
    let metadata = fs::symlink_metadata(&source).map_err(|source_err| Error::Read {
        path: source.clone(),
        source: source_err,
    })?;
    if metadata.is_dir() {
        return Err(invalid(format!("{} is a directory", file.display())));
    }
    let place = place(store, file, &source, record)?;
    // The record whose stem gets the lines.
    let citing = record.unwrap_or(&place.record_id);
    if citing != place.record_id && stem_number.is_none() {
        return Err(invalid(format!(
            "{} is stored under record `{}` and stays there: give `--stem <n>` to cite it from a stem of `{citing}`",
            file.display(),
            place.record_id
        )));
    }
    let record_path = record_rel_path(citing);
    // An artifact is evidence for a record. Without the record it would sit in the
    // store with nothing to say what it shows.
    for id in [place.record_id.as_str(), citing] {
        if !store.has_record(id) {
            return Err(invalid(format!(
                "no record `{id}`: create it with `epistem new` before adding its artifact"
            )));
        }
    }

    // The record is read before anything is annexed, so that a stem that is not there
    // stops the command while nothing has changed.
    if let Some(number) = stem_number {
        with_stem(store, citing, number)?;
    }

    // Not under the store's lock: git-annex can take minutes over a large file, and
    // other commands must not wait for it. git and git-annex lock what they write.
    let key = annex_at(store, &source, &place)?;
    let Place {
        artifact, rel_path, ..
    } = &place;
    if !fs::symlink_metadata(&place.destination).is_ok_and(|metadata| metadata.is_symlink()) {
        return Err(invalid(format!(
            "{rel_path} was not added as a locked annexed file"
        )));
    }
    writeln!(
        out,
        "artifact = {}\nkey = {}",
        edit::string(artifact),
        edit::string(&key)
    )
    .map_err(Error::Output)?;

    if let Some(number) = stem_number {
        // The record is read again under the lock, since another command may have
        // written it while the file was annexed.
        let _lock = store.lock()?;
        let text = with_stem(store, citing, number)?;
        let changes = [
            Change::stem_text(number, "artifact", artifact),
            Change::stem_text(number, "key", &key),
        ];
        // The file is annexed by now. A record that cannot take the two fields, such as
        // one at its size limit, is left as it is, and the lines above say what to cite.
        stem::save(
            store,
            citing,
            &text,
            &changes,
            |record| {
                record.stems.get(number - 1).is_some_and(|stem| {
                    stem.text("artifact") == Some(artifact.as_str())
                        && stem.text("key") == Some(key.as_str())
                })
            },
            today,
            &format!("stem {number} of {record_path} was not changed"),
        )?;
        writeln!(out, "wrote them into stem {number} of {record_path}").map_err(Error::Output)?;
    }
    Ok(())
}

/// Finds the artifact that `path` names: as a stem cites it (`.artifacts/...`), relative
/// to the current directory, or relative to the repository root.
fn locate(store: &Store, path: &Path) -> Result<PathBuf, Error> {
    let exists = |candidate: &Path| fs::symlink_metadata(candidate).is_ok();
    if path.starts_with(ARTIFACTS_DIR) {
        let cited = store.dir().join(path);
        if exists(&cited) {
            return Ok(cited);
        }
    }
    if let Ok(from_here) = absolute(path)
        && exists(&from_here)
    {
        return Ok(from_here);
    }
    let from_root = store.root().join(path);
    if exists(&from_root) {
        return Ok(from_root);
    }
    Err(invalid(format!("no artifact at {}", path.display())))
}

pub(crate) fn get(store: &Store, path: &Path, out: &mut dyn Write) -> Result<(), Error> {
    annex::require(store.root())?;
    let full = locate(store, path)?;
    let inside = full
        .strip_prefix(artifacts_dir(store))
        .ok()
        .and_then(names)
        .ok_or_else(|| {
            invalid(format!(
                "{} is not under {STORE_DIR}/{ARTIFACTS_DIR}/",
                path.display()
            ))
        })?;
    let rel_path = format!("{STORE_DIR}/{ARTIFACTS_DIR}/{}", inside.join("/"));
    annex::get(store.root(), &rel_path)?;
    if fs::metadata(&full).is_err() {
        return Err(invalid(format!(
            "the content of {rel_path} is still absent"
        )));
    }
    writeln!(out, "{}", full.display()).map_err(Error::Output)
}

struct Citation<'a> {
    file: &'a RecordFile,
    label: String,
    /// The artifact's path relative to the repository root.
    path: String,
    key: &'a str,
}

fn citations(files: &[RecordFile]) -> Vec<Citation<'_>> {
    content::stems(files)
        .filter_map(|(file, label, stem)| {
            let path = format!("{STORE_DIR}/{}", stem.text("artifact")?);
            Some(Citation {
                file,
                label,
                path,
                key: stem.text("key")?,
            })
        })
        .collect()
}

/// The git-annex version, files under `.artifacts/` that are not annexed, cited keys
/// that do not match, and artifacts with no known copy.
pub(crate) fn check(
    root: &Path,
    tracked: &[git::Tracked],
    files: &[RecordFile],
) -> Result<Vec<Finding>, Error> {
    let artifacts_dir = format!("{STORE_DIR}/{ARTIFACTS_DIR}");
    let cited = citations(files);
    // A store without artifacts is checked without git-annex, whichever version is
    // installed. A distribution's package can be older than the minimum, and that must
    // not fail the check of a store that never uses it.
    if tracked.is_empty() && cited.is_empty() {
        return Ok(Vec::new());
    }
    // An old git-annex is not run on the repository, so the artifact checks are skipped
    // along with it. The reader may be an agent in a hook, which should report this and
    // leave the machine's packages alone.
    let unusable = match annex::probe(root)? {
        Availability::Usable => None,
        Availability::TooOld(found) => Some(format!(
            "git-annex {found} is older than the minimum {}, so the artifacts cannot be checked. Upgrading it {NOT_FOR_AN_AGENT}",
            annex::MIN_VERSION
        )),
        Availability::Missing(reason) => Some(format!(
            "git-annex is not available ({reason}), so the artifacts cannot be checked. Installing it {NOT_FOR_AN_AGENT}"
        )),
    };
    if let Some(message) = unusable {
        return Ok(vec![Finding::error(
            Check::AnnexVersion,
            STORE_DIR,
            message,
        )]);
    }

    let has_links = tracked.iter().any(|file| file.mode == git::SYMLINK_MODE);
    let located = if has_links {
        annex::whereis(root, &artifacts_dir)?
    } else {
        Vec::new()
    };
    let located: BTreeMap<&str, &annex::Located> = located
        .iter()
        .map(|file| (file.path.as_str(), file))
        .collect();

    let mut findings = Vec::new();
    for file in tracked {
        let message = if file.mode != git::SYMLINK_MODE {
            // An unlocked annexed file is staged as a small text file that names the
            // content. It is already in the annex and only has to be locked again.
            if git::staged_bytes(root, &file.path, annex::MAX_POINTER_BYTES)?
                .is_some_and(|staged| annex::is_pointer(&staged))
            {
                format!(
                    "an unlocked annexed file: lock it with `git annex lock {}`",
                    file.path
                )
            } else {
                "tracked as an ordinary file and not a locked annexed file: remove it from git and add it with `epistem artifact add`".to_owned()
            }
        } else if !located.contains_key(file.path.as_str()) {
            "a symbolic link that git-annex does not know: add artifacts with `epistem artifact add`"
                .to_owned()
        } else {
            continue;
        };
        findings.push(Finding::error(Check::ArtifactBlob, &file.path, message));
    }
    for (path, file) in &located {
        if file.copies == 0 {
            findings.push(Finding::warning(
                Check::ArtifactCopies,
                *path,
                "no repository is known to hold its content".to_owned(),
            ));
        }
    }
    // An artifact is added before a stem names it, so every artifact passes through
    // this state, and it is a warning.
    for path in located.keys() {
        if !cited.iter().any(|citation| citation.path == *path) {
            findings.push(Finding::warning(
                Check::ArtifactUncited,
                *path,
                format!(
                    "no stem cites it: write it into one with `epistem artifact add {path} --stem <n>`"
                ),
            ));
        }
    }
    let tracked_paths: BTreeSet<&str> = tracked.iter().map(|file| file.path.as_str()).collect();
    for Citation {
        file,
        label,
        path,
        key,
    } in &cited
    {
        let message = match located.get(path.as_str()) {
            Some(found) if found.key == *key => continue,
            Some(found) => {
                format!(
                    "{label}: cites key `{key}` but `{path}` has key `{}`",
                    found.key
                )
            }
            None if tracked_paths.contains(path.as_str()) => {
                format!("{label}: `{path}` is not an annexed file, so its key cannot match")
            }
            None => format!(
                "{label}: `{path}` is not in the store: add the file with `epistem artifact add`"
            ),
        };
        findings.push(Finding::error(Check::ArtifactKey, file.rel_path(), message));
    }
    Ok(findings)
}

/// The end of a finding about a git-annex that cannot be used. Changing the machine's
/// packages is not something an agent should do to make a check pass.
const NOT_FOR_AN_AGENT: &str =
    "is for the person who runs this machine: tell them, and do not install packages yourself";

#[cfg(test)]
mod tests {
    use super::*;

    const BYTES: &[u8] = b"capture bytes";
    // `printf 'capture bytes' | shasum -a 256`
    const DIGEST: &str = "e8873af2f1f29756578867d0f90bd3dc73e653f39f7cda5603d3c012d11b4ecb";

    fn store() -> Store {
        Store::at(PathBuf::from("/repo"))
    }

    fn refusal(source: &str, record: Option<&str>) -> String {
        let source = Path::new(source);
        place(&store(), source, source, record)
            .err()
            .expect("the file has no place")
            .to_string()
    }

    #[test]
    fn a_key_names_content_by_its_size_and_digest() {
        let names_it = [
            format!("SHA256E-s13--{DIGEST}.bin"),
            format!("SHA256E-s13--{DIGEST}"),
            // git-annex keeps more than one extension of a file name.
            format!("SHA256E-s13--{DIGEST}.tar.gz"),
        ];
        for key in &names_it {
            assert!(key_names(key, BYTES), "{key}");
        }
        assert!(!key_names(&names_it[0], b"capture bytez"));
        let does_not = [
            format!("SHA256E-s14--{DIGEST}.bin"),
            format!("SHA256E-s13--{}.bin", DIGEST.replace('e', "f")),
            // A backend that `artifact add` does not use, and text that is no key.
            format!("SHA256-s13--{DIGEST}"),
            format!("MD5E-s13--{DIGEST}.bin"),
            format!("SHA256E-s13-{DIGEST}.bin"),
            format!("SHA256E-s--{DIGEST}.bin"),
            format!("s13--{DIGEST}"),
            String::new(),
        ];
        for key in &does_not {
            assert!(!key_names(key, BYTES), "{key}");
        }
    }

    #[test]
    fn a_file_from_outside_the_store_goes_under_the_record_it_is_added_for() {
        let source = Path::new("/elsewhere/capture.bin");
        let place = place(&store(), source, source, Some("sleep-current")).unwrap();
        assert_eq!(place.record_id, "sleep-current");
        assert_eq!(place.artifact, ".artifacts/sleep-current/capture.bin");
        assert_eq!(
            place.rel_path,
            "epistem/.artifacts/sleep-current/capture.bin"
        );
        assert_eq!(
            place.destination,
            Path::new("/repo/epistem/.artifacts/sleep-current/capture.bin")
        );
        assert!(place.copied);

        assert_eq!(
            refusal("/elsewhere/capture.bin", None),
            "--record <id> is required for a file outside the store"
        );
        assert_eq!(
            refusal("/elsewhere/capture.bin", Some("Sleep Current")),
            "`Sleep Current` is not a valid record id"
        );
        // A file of the store that is not an artifact is outside the artifact directory.
        assert_eq!(
            refusal("/repo/epistem/sleep-current.md", None),
            "--record <id> is required for a file outside the store"
        );
    }

    #[test]
    fn a_file_in_the_artifact_directory_stays_under_the_record_its_directory_names() {
        let source = Path::new("/repo/epistem/.artifacts/sleep-current/capture.bin");
        // The record that the artifact is added for can be another one.
        for record in [None, Some("other")] {
            let place = place(&store(), source, source, record).unwrap();
            assert_eq!(place.record_id, "sleep-current");
            assert_eq!(place.artifact, ".artifacts/sleep-current/capture.bin");
            assert_eq!(place.destination, source);
            assert!(!place.copied);
        }
        for misplaced in [
            "/repo/epistem/.artifacts/capture.bin",
            "/repo/epistem/.artifacts/sleep-current/raw/capture.bin",
        ] {
            assert_eq!(
                refusal(misplaced, Some("sleep-current")),
                format!("{misplaced} is not at epistem/.artifacts/<record-id>/<file>")
            );
        }
        assert_eq!(
            refusal("/repo/epistem/.artifacts/Sleep/capture.bin", None),
            "`Sleep` is not a valid record id"
        );
    }

    #[test]
    fn an_artifact_is_found_as_a_stem_cites_it_and_from_the_repository_root() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let store = Store::at(root.clone());
        let dir = root.join("epistem/.artifacts/found-by-locate");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("capture.bin"), BYTES).unwrap();
        // An annexed file whose content is absent is a link that leads nowhere. It is
        // found all the same, since `artifact get` is how the content gets there.
        std::os::unix::fs::symlink("../../../.git/annex/objects/absent", dir.join("absent.bin"))
            .unwrap();

        for name in ["capture.bin", "absent.bin"] {
            let found = dir.join(name);
            let cited = format!(".artifacts/found-by-locate/{name}");
            assert_eq!(locate(&store, Path::new(&cited)).unwrap(), found);
            let from_root = format!("epistem/{cited}");
            assert_eq!(locate(&store, Path::new(&from_root)).unwrap(), found);
        }
        let missing = locate(&store, Path::new(".artifacts/found-by-locate/other.bin"));
        assert_eq!(
            missing.unwrap_err().to_string(),
            "no artifact at .artifacts/found-by-locate/other.bin"
        );
    }
}
