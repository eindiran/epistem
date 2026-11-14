//! `epistem artifact add` and `epistem artifact get`.
//!
//! An artifact is stored as `epistem/.artifacts/<record-id>/<file>`, annexed and locked.
//! A locked file whose content is absent is a dangling symbolic link and fails to open,
//! where an unlocked one would be pointer text that reads like content.

use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use crate::annex;
use crate::error::Error;
use crate::new::toml_string;
use crate::record::is_slug;
use crate::store::{ARTIFACTS_DIR, STORE_DIR, Store};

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
            "annex.dotfiles is not set, so git-annex would add the file to git as an ordinary blob: run `epistem init`"
                .to_owned(),
        ));
    }
    Ok(())
}

/// Annexes `file` as an artifact of `record` and prints the `artifact` and `key` lines
/// for a stem.
///
/// A file outside the store is copied in and the original is left where it is. A file
/// already at `.artifacts/<record-id>/<file>` is annexed in place, and `record` may then
/// be omitted.
pub(crate) fn add(
    store: &Store,
    file: &Path,
    record: Option<&str>,
    out: &mut dyn Write,
) -> Result<(), Error> {
    require_store(store)?;
    let source = absolute(file)?;
    let metadata = fs::symlink_metadata(&source).map_err(|source_err| Error::Read {
        path: source.clone(),
        source: source_err,
    })?;
    if metadata.is_dir() {
        return Err(invalid(format!("{} is a directory", file.display())));
    }

    let artifacts = artifacts_dir(store);
    let (record_id, name, copied) = if let Ok(inside) = source.strip_prefix(&artifacts) {
        let [in_place_record, name] = names(inside).unwrap_or_default()[..] else {
            return Err(invalid(format!(
                "{} is not at {STORE_DIR}/{ARTIFACTS_DIR}/<record-id>/<file>",
                file.display()
            )));
        };
        if record.is_some_and(|record| record != in_place_record) {
            return Err(invalid(format!(
                "{} is under record `{in_place_record}`, which does not match --record",
                file.display()
            )));
        }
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
    let rel_path = format!("{STORE_DIR}/{artifact}");
    let destination = artifacts.join(&record_id).join(&name);
    if copied {
        if fs::symlink_metadata(&destination).is_ok() {
            return Err(invalid(format!("{rel_path} already exists")));
        }
        let write_error = |source| Error::Write {
            path: destination.clone(),
            source,
        };
        fs::create_dir_all(artifacts.join(&record_id)).map_err(write_error)?;
        fs::copy(&source, &destination).map_err(write_error)?;
    }

    let key = match annex::add(store.root(), &rel_path) {
        Ok(key) => key,
        Err(err) => {
            if copied {
                // The copy is not an artifact until it is annexed. If removing it fails
                // too, the error from git-annex is the one to report.
                let _ = fs::remove_file(&destination);
            }
            return Err(err);
        }
    };
    if !fs::symlink_metadata(&destination).is_ok_and(|metadata| metadata.is_symlink()) {
        return Err(invalid(format!(
            "{rel_path} was not added as a locked annexed file"
        )));
    }
    writeln!(
        out,
        "artifact = {}\nkey = {}",
        toml_string(&artifact),
        toml_string(&key)
    )
    .map_err(Error::Output)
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

/// Fetches the content of the artifact at `path` from a git-annex remote and prints the
/// file's absolute path.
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
