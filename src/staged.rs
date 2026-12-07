//! The store as it is in the git index, for `epistem check --staged`.
//!
//! A commit records the index, which can differ from the work tree. The files that the
//! check reads are exported from the index into a temporary directory laid out like the
//! repository. Only those files are exported, so the cost does not grow with the
//! repository.

use std::fs;
use std::path::PathBuf;

use tempfile::TempDir;

use crate::error::Error;
use crate::git::{self, SYMLINK_MODE};
use crate::layout::{AGENTS_FILE, ARTIFACTS_DIR, STORE_DIR};
use crate::store::{self, Store};

/// A path added with `git add --intent-to-add` is in the index with no content, and the
/// commit leaves it out, so it is left out here. A path whose merge is not resolved has
/// no staged version to read, and the check cannot say anything about the commit until
/// it is resolved: that is an error, naming each such path once.
fn staged_files(root: &std::path::Path, paths: &[&str]) -> Result<Vec<git::Tracked>, Error> {
    let entries = git::tracked(root, paths)?;
    let mut unmerged: Vec<&str> = entries
        .iter()
        .filter(|entry| entry.stage != 0)
        .map(|entry| entry.path.as_str())
        .collect();
    unmerged.dedup();
    if !unmerged.is_empty() {
        return Err(Error::Invalid(format!(
            "the merge is not resolved for {}: resolve it and stage the result, then run the check again",
            unmerged.join(", ")
        )));
    }
    let intended = git::intent_to_add(root, paths)?;
    Ok(entries
        .into_iter()
        .filter(|entry| !intended.contains(&entry.path))
        .collect())
}

/// Splits the staged files of the store into the paths to export and the Markdown files
/// that cannot be exported because their names are not UTF-8. Artifacts are in neither.
///
/// A name that is not UTF-8 cannot be given back to git as text, and not every file
/// system can hold it. The second list has such paths with the invalid bytes replaced,
/// which is enough to report them.
fn exportable(staged: &[git::Tracked]) -> (Vec<&str>, Vec<String>) {
    let artifacts = format!("{STORE_DIR}/{ARTIFACTS_DIR}/");
    let mut paths = Vec::new();
    let mut misnamed = Vec::new();
    for file in staged {
        if file.path.starts_with(&artifacts) {
            continue;
        }
        if file.utf8 {
            paths.push(file.path.as_str());
        } else if store::is_markdown(&file.path) {
            misnamed.push(file.path.clone());
        }
    }
    (paths, misnamed)
}

/// Files of a repository as they are in its index.
#[derive(Debug)]
pub(crate) struct Snapshot {
    /// Removed with everything in it when the snapshot is dropped.
    dir: TempDir,
    store: Store,
    repo_root: PathBuf,
    misnamed: Vec<String>,
}

impl Snapshot {
    /// Exports the staged records and `AGENTS.md` of `repo`. Artifacts are left out:
    /// their checks ask git and git-annex about the repository itself.
    pub(crate) fn of_store(repo: &Store) -> Result<Self, Error> {
        let dir = tempfile::Builder::new()
            .prefix("epistem-staged-")
            .tempdir()
            .map_err(|source| Error::Write {
                path: std::env::temp_dir(),
                source,
            })?;
        let staged = staged_files(repo.root(), &[STORE_DIR, AGENTS_FILE])?;
        let (paths, misnamed) = exportable(&staged);
        git::checkout_index(repo.root(), dir.path(), &paths)?;
        let snapshot = Self {
            store: Store::at(dir.path().to_path_buf()),
            dir,
            repo_root: repo.root().to_path_buf(),
            misnamed,
        };
        // A link among them is read through, such as an `AGENTS.md` that names
        // `CLAUDE.md`. What it names is exported as staged, so that the link leads to
        // what the commit holds.
        for link in paths.iter().filter(|path| {
            staged
                .iter()
                .any(|file| file.path == **path && file.mode == SYMLINK_MODE)
        }) {
            snapshot.export_target(link)?;
        }
        Ok(snapshot)
    }

    /// Exports the staged file that the exported link at `path` names, when it names a
    /// file in the index.
    fn export_target(&self, path: &str) -> Result<(), Error> {
        let Some(target) = store::link_target(self.dir.path(), path) else {
            return Ok(());
        };
        let named = staged_files(&self.repo_root, &[&target])?;
        if named.iter().any(|file| file.path == target && file.utf8) {
            git::checkout_index(&self.repo_root, self.dir.path(), &[&target])?;
        }
        Ok(())
    }

    /// A store rooted at the exported files.
    pub(crate) fn store(&self) -> &Store {
        &self.store
    }

    /// The staged Markdown files of the store that were not exported because their
    /// names are not UTF-8, as paths relative to the repository root with the invalid
    /// bytes replaced.
    pub(crate) fn misnamed(&self) -> &[String] {
        &self.misnamed
    }

    /// Exports more staged files, such as those that `source` stems cite. `paths` are
    /// relative to the repository root. A path that is not a file in the index is left
    /// out, so the reader finds it missing.
    pub(crate) fn add(&self, paths: &[&str]) -> Result<(), Error> {
        if paths.is_empty() {
            return Ok(());
        }
        // A path that names a directory lists the files below it, which are not wanted.
        let staged: Vec<_> = staged_files(&self.repo_root, paths)?
            .into_iter()
            .filter(|file| file.utf8 && paths.contains(&file.path.as_str()))
            .collect();
        let found: Vec<&str> = staged.iter().map(|file| file.path.as_str()).collect();
        git::checkout_index(&self.repo_root, self.dir.path(), &found)?;
        for file in staged.iter().filter(|file| file.mode == SYMLINK_MODE) {
            self.retarget(&file.path).map_err(|source| Error::Write {
                path: self.dir.path().join(&file.path),
                source,
            })?;
        }
        Ok(())
    }

    /// Exports the staged content of `paths`, each of which is a file in the index with
    /// no merge to resolve.
    pub(crate) fn export(&self, paths: &[&str]) -> Result<(), Error> {
        git::checkout_index(&self.repo_root, self.dir.path(), paths)
    }

    /// Points an exported symbolic link at what the staged link refers to in the
    /// repository. A relative target, such as the one of a locked annexed file, would
    /// otherwise be looked up from the temporary directory, where it does not exist.
    #[cfg(unix)]
    fn retarget(&self, path: &str) -> std::io::Result<()> {
        let exported = self.dir.path().join(path);
        let target = fs::read_link(&exported)?;
        if target.is_relative() {
            let in_repo = self.repo_root.join(path);
            let from = in_repo.parent().unwrap_or(&self.repo_root);
            fs::remove_file(&exported)?;
            std::os::unix::fs::symlink(from.join(target), &exported)?;
        }
        Ok(())
    }

    #[cfg(not(unix))]
    fn retarget(&self, _path: &str) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exported(snapshot: &Snapshot, path: &str) -> bool {
        snapshot.store().root().join(path).exists()
    }

    /// A repository with `files` written and those in `staged` added to the index.
    fn repo(files: &[(&str, &str)], staged: &[&str]) -> (TempDir, Store) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let git = |args: &[&str]| {
            git::testing::git(&root, args);
        };
        git(&["init", "--quiet"]);
        for (path, content) in files {
            let full = root.join(path);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, content).unwrap();
        }
        for path in staged {
            git(&["add", "--", path]);
        }
        (temp, Store::at(root))
    }

    #[test]
    fn only_staged_records_and_the_block_file_are_exported() {
        let (_temp, store) = repo(
            &[
                ("AGENTS.md", "staged block\n"),
                ("epistem/staged.md", "staged\n"),
                ("epistem/sub/misplaced.md", "staged\n"),
                ("epistem/untracked.md", "draft\n"),
                ("epistem/.artifacts/staged/capture.bin", "bytes\n"),
                ("src/code.rs", "fn main() {}\n"),
            ],
            &[
                "AGENTS.md",
                "epistem/staged.md",
                "epistem/sub/misplaced.md",
                "epistem/.artifacts/staged/capture.bin",
                "src/code.rs",
            ],
        );
        // An edit after staging is not part of the commit.
        fs::write(store.root().join("epistem/staged.md"), "edited\n").unwrap();

        let snapshot = Snapshot::of_store(&store).unwrap();
        let read = |path: &str| fs::read_to_string(snapshot.store().root().join(path)).unwrap();
        assert_eq!(read("epistem/staged.md"), "staged\n");
        assert_eq!(read("AGENTS.md"), "staged block\n");
        assert!(exported(&snapshot, "epistem/sub/misplaced.md"));
        for left_out in [
            "epistem/untracked.md",
            "epistem/.artifacts/staged/capture.bin",
            "src/code.rs",
        ] {
            assert!(!exported(&snapshot, left_out), "{left_out}");
        }
    }

    #[test]
    fn a_staged_name_that_is_not_utf8_is_listed_and_not_exported() {
        let tracked = |path: &str, utf8: bool| git::Tracked {
            mode: "100644".to_owned(),
            stage: 0,
            path: path.to_owned(),
            utf8,
        };
        let staged = [
            tracked("AGENTS.md", true),
            tracked("epistem/good.md", true),
            tracked("epistem/bad\u{fffd}.md", false),
            tracked("epistem/sub/bad\u{fffd}.md", false),
            // Not Markdown, so no check reads it, and not exported.
            tracked("epistem/notes\u{fffd}.txt", false),
            tracked("epistem/.artifacts/good/capture.bin", true),
            tracked("epistem/.artifacts/good/bad\u{fffd}.md", false),
        ];
        let (paths, misnamed) = exportable(&staged);
        assert_eq!(paths, ["AGENTS.md", "epistem/good.md"]);
        assert_eq!(
            misnamed,
            ["epistem/bad\u{fffd}.md", "epistem/sub/bad\u{fffd}.md"]
        );
    }

    #[test]
    fn cited_files_are_added_as_staged_and_a_missing_one_is_left_out() {
        let (_temp, store) = repo(
            &[
                ("src/code.rs", "staged\n"),
                ("src/deep/other.rs", "other\n"),
                ("src/untracked.rs", "new\n"),
            ],
            &["src/code.rs", "src/deep/other.rs"],
        );
        fs::write(store.root().join("src/code.rs"), "edited\n").unwrap();

        let snapshot = Snapshot::of_store(&store).unwrap();
        // `src/deep` names a directory, and a leading `:(` would be read as pathspec
        // magic, which git rejects when it does not know the word.
        snapshot
            .add(&[
                "src/code.rs",
                "src/untracked.rs",
                "src/absent.rs",
                "src/deep",
                ":(nonsense)src/code.rs",
            ])
            .unwrap();
        let root = snapshot.store().root();
        assert_eq!(
            fs::read_to_string(root.join("src/code.rs")).unwrap(),
            "staged\n"
        );
        for left_out in ["src/untracked.rs", "src/absent.rs", "src/deep/other.rs"] {
            assert!(!exported(&snapshot, left_out), "{left_out}");
        }
        // Adding a file a second time replaces it.
        snapshot.add(&["src/code.rs"]).unwrap();
    }

    #[test]
    fn the_snapshot_is_removed_when_it_is_dropped() {
        let (_temp, store) = repo(&[("epistem/r.md", "r\n")], &["epistem/r.md"]);
        let snapshot = Snapshot::of_store(&store).unwrap();
        let dir = snapshot.store().root().to_path_buf();
        assert!(dir.join("epistem/r.md").is_file());
        drop(snapshot);
        assert!(!dir.exists());
    }
}
