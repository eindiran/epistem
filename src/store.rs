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

    /// Every record file in the store, sorted by file name. A store directory that does
    /// not exist has no records.
    pub(crate) fn load(&self) -> Result<Vec<RecordFile>, Error> {
        let dir = self.dir();
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => return Err(Error::Read { path: dir, source }),
        };
        let mut paths = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|source| Error::Read {
                path: dir.clone(),
                source,
            })?;
            let path = entry.path();
            let is_record = path
                .extension()
                .is_some_and(|extension| extension == RECORD_EXTENSION)
                && path.is_file();
            if is_record {
                paths.push(path);
            }
        }
        paths.sort();
        paths.iter().map(|path| RecordFile::read(path)).collect()
    }
}

/// The path of a record relative to the repository root, as messages and the index show
/// it.
pub(crate) fn record_rel_path(file_id: &str) -> String {
    format!("{STORE_DIR}/{file_id}.{RECORD_EXTENSION}")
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
    fn records_load_sorted_by_name_and_other_files_are_left_out() {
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
    fn a_file_that_is_not_utf8_is_kept_with_a_reason() {
        let file = RecordFile::from_bytes("r".to_owned(), b"+++\nid = \"\xff\"\n+++\n");
        assert_eq!(file.parsed, Err("the file is not valid UTF-8".to_owned()));
        // The size on disk. The text is longer, since the invalid byte is replaced by a
        // three-byte character.
        assert_eq!(file.size_bytes, 17);
        assert_eq!(file.text.len(), 19);
    }
}
