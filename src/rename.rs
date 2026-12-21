//! `epistem rename`: gives a record another id, and rewrites what names it.

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;

use jiff::civil::Date;

use crate::content;
use crate::edit::{self, Change};
use crate::error::Error;
use crate::layout::{ARTIFACTS_DIR, STORE_DIR};
use crate::record::is_slug;
use crate::references;
use crate::remove::reindex;
use crate::stem;
use crate::store::{self, RecordFile, Store, record_rel_path};

/// Renames the record `id` to `new_id`: the file, its `id` field, the `record` stems of
/// other records that cite it, and the pointers to it in records and in tracked files.
/// Artifacts stay in the directory of the old id, where the stems cite them.
///
/// Nothing is written when a record would then fail `epistem check` in a way it does not
/// fail now.
pub(crate) fn rename(
    store: &Store,
    id: &str,
    new_id: &str,
    today: Date,
    out: &mut dyn Write,
) -> Result<(), Error> {
    if !is_slug(new_id) {
        return Err(Error::Invalid(format!(
            "`{new_id}` is not a valid record id: use lowercase letters and digits joined by single hyphens"
        )));
    }
    let _lock = store.lock()?;
    let (text, before) = stem::load(store, id)?;
    let path = record_rel_path(id);
    let new_path = record_rel_path(new_id);
    if id == new_id {
        return Err(Error::Invalid(format!("{path} has that id already")));
    }
    let new_full = store.record_path(new_id)?;
    // Asked of the file system, which may ignore letter case.
    if new_full.exists() {
        return Err(Error::Invalid(format!("{new_path} already exists")));
    }
    store::require_writable(&store.agents_path())?;
    let not_renamed = format!("{path} was not renamed");

    let files = store.load()?;
    let mut ids: BTreeSet<&str> = files
        .iter()
        .map(|file| file.file_id.as_str())
        .filter(|other| *other != id)
        .collect();
    ids.insert(new_id);
    let rewrite = references::plan(store, &files, id, new_id, &ids, today)?;

    let (edited, _) = edit::apply(
        &text,
        new_id,
        &[Change::record_text("id", new_id)],
        |record| record.id == new_id && record.stems == before.record.stems,
    )
    .map_err(|message| Error::Record {
        path: path.clone(),
        message,
    })?;
    // The record can point to itself.
    let (edited, _) = references::repoint_text(&edited, id, new_id);
    // Compared with the text as it was under the new name, so that only what the rename
    // adds counts: a longer id can take the file over its size limit.
    let was = RecordFile::from_bytes(new_id.to_owned(), text.as_bytes());
    let now = RecordFile::from_bytes(new_id.to_owned(), edited.as_bytes());
    let errors = content::introduced(store.root(), &ids, Some(&was), &now, today)?;
    if !errors.is_empty() {
        return Err(content::refusal(&not_renamed, &errors));
    }

    if !store::create_file(&new_full, &edited)? {
        return Err(Error::Invalid(format!("{new_path} already exists")));
    }
    let drifted = rewrite.write(store)?;
    let old_full = store.record_path(id)?;
    fs::remove_file(&old_full).map_err(|source| Error::Write {
        path: old_full,
        source,
    })?;

    let mut say = |line: &str| writeln!(out, "{line}").map_err(Error::Output);
    say(&format!("renamed {path} to {new_path}"))?;
    for note in rewrite.notes.iter().chain(&drifted) {
        say(note)?;
    }
    if store.dir().join(ARTIFACTS_DIR).join(id).is_dir() {
        say(&format!(
            "Its artifacts stay under `{STORE_DIR}/{ARTIFACTS_DIR}/{id}/`, where the stems cite them."
        ))?;
    }
    reindex(store, out)
}
