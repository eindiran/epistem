//! What names a record, and the rewrite of those names when a record gets another id or
//! is merged into another record: `record` stems, pointers in the text of the other
//! records, and pointers in the tracked files outside the store.
//!
//! A rewrite is planned first and written afterward, so that a record it would break
//! stops the command before any file has changed.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use jiff::civil::Date;

use crate::content;
use crate::edit::{self, Change};
use crate::error::Error;
use crate::finding::Check;
use crate::pointers::{self, Pointer};
use crate::record::{self, Stem};
use crate::state::{self, Cited};
use crate::stem;
use crate::store::{self, RecordFile, Store, record_rel_path};

/// What names a record, besides the record itself and the index.
#[derive(Debug, Default)]
pub(crate) struct Named {
    /// The records that cite it in a `record` stem, each with the numbers of those stems,
    /// counted from 1.
    pub(crate) premises: Vec<(String, Vec<usize>)>,
    /// The records whose text points to it as `epistem/<id>.md`.
    pub(crate) records: Vec<String>,
    /// The pointers in tracked files outside the store.
    pub(crate) files: Vec<Pointer>,
}

/// The numbers of the `record` stems among `stems` that cite the record `id`.
fn premises_of(stems: &[Stem], id: &str) -> Vec<usize> {
    stems
        .iter()
        .enumerate()
        .filter(|(_, stem)| state::premise(stem) == Some(id))
        .map(|(index, _)| index + 1)
        .collect()
}

/// Finds what names the record `id` among `files`, the records of the store, and in the
/// tracked files outside it.
pub(crate) fn named(store: &Store, files: &[RecordFile], id: &str) -> Result<Named, Error> {
    let mut named = Named::default();
    for file in files.iter().filter(|file| file.file_id != id) {
        let stems = premises_of(file.stems(), id);
        if !stems.is_empty() {
            named.premises.push((file.file_id.clone(), stems));
        }
        let points = file
            .text
            .lines()
            .flat_map(pointers::pointed)
            .any(|pointed| pointed == id);
        if points {
            named.records.push(file.file_id.clone());
        }
    }
    named.files = pointers::scan(store.root(), false, &[])?
        .into_iter()
        .filter(|pointer| pointer.id == id)
        .collect();
    Ok(named)
}

/// `text` with every pointer to the record `from` changed to name `to`, and the number
/// of lines that changed. Line endings stay as they are.
pub(crate) fn repoint_text(text: &str, from: &str, to: &str) -> (String, usize) {
    let mut changed = 0;
    let rewritten = text
        .split_inclusive('\n')
        .map(|line| {
            pointers::repointed(line, from, to).map_or_else(
                || line.to_owned(),
                |rewritten| {
                    changed += 1;
                    rewritten
                },
            )
        })
        .collect();
    (rewritten, changed)
}

/// A planned rewrite of everything that names one record, so that it names another.
#[derive(Debug, Default)]
pub(crate) struct Rewrite {
    /// The records to write: id and new text.
    records: Vec<(String, String)>,
    /// The tracked files to write: path relative to the repository root and new text.
    files: Vec<(String, String)>,
    /// `source` stems that cite a file of `files` and matched it before the rewrite:
    /// record id and stem number.
    quoting: Vec<(String, usize)>,
    /// One line for the writer about each file the rewrite changes or could not change.
    pub(crate) notes: Vec<String>,
}

/// The `source` stems of `files` that cite one of `paths` in the work tree and match it
/// now: record id and stem number.
fn matching_quotes(
    store: &Store,
    files: &[RecordFile],
    paths: &BTreeSet<&str>,
) -> Vec<(String, usize)> {
    let mut quoting = Vec::new();
    for file in files {
        for (index, stem) in file.stems().iter().enumerate() {
            let cites = matches!(Cited::of(stem), Some(Cited::File(path)) if paths.contains(path));
            if cites
                && state::source_drift(store.root(), store.root(), stem)
                    .is_ok_and(|drift| drift.is_empty())
            {
                quoting.push((file.file_id.clone(), index + 1));
            }
        }
    }
    quoting
}

/// The text of the record `file` once it names `to` where it named `from`, or `None`
/// when it names `from` nowhere. A `record` stem is changed to cite `to`, or removed
/// when the record cites `to` already. A judgment that covered the stems is carried
/// over: the premise has another name, and the record was not judged against less.
fn repointed_record(
    store: &Store,
    file: &RecordFile,
    from: &str,
    to: &str,
    notes: &mut Vec<String>,
) -> Result<Option<String>, Error> {
    let path = file.rel_path();
    let Some(before) = file.record() else {
        // A file that is not a record still gets its pointers rewritten.
        let (text, lines) = repoint_text(&file.text, from, to);
        if lines == 0 {
            return Ok(None);
        }
        notes.push(format!("{path}: its text now points to `{to}`"));
        return Ok(Some(text));
    };
    let by_hand = |message: String| Error::Record {
        path: path.clone(),
        message,
    };
    let citing = premises_of(&before.stems, from);
    let cites_target = !premises_of(&before.stems, to).is_empty();
    let mut changes = Vec::new();
    // The first stem takes the new id. A second one, or any when the record cites the
    // target already, would cite one premise twice.
    let (kept, dropped) = if cites_target {
        (&[][..], &citing[..])
    } else {
        citing.split_at(citing.len().min(1))
    };
    for number in kept {
        changes.push(Change::stem_text(*number, "id", to));
    }
    // From the last one, so that the numbers of the others stay as they are.
    for number in dropped.iter().rev() {
        changes.push(Change::RemoveStem(*number));
    }
    let expected = before.stems.len() - dropped.len();
    let (edited, _) = edit::apply(&file.text, &file.file_id, &changes, |record| {
        record.stems.len() == expected && premises_of(&record.stems, from).is_empty()
    })
    .map_err(by_hand)?;
    let (mut text, lines) = repoint_text(&edited, from, to);
    if citing.is_empty() && lines == 0 {
        return Ok(None);
    }
    let after = record::parse(&text, &file.file_id).map_err(by_hand)?;
    let evidence_changed = state::evidence(&before.stems) != state::evidence(&after.record.stems);
    if evidence_changed
        && before.confidence.is_some()
        && stem::judgment_covers(store, &file.file_id, before)?
    {
        let judged = state::evidence_digest(&after.record.stems);
        let (carried, _) = edit::apply(
            &text,
            &file.file_id,
            &[Change::record_text("judged", &judged)],
            |record| record.judged.as_deref() == Some(judged.as_str()),
        )
        .map_err(by_hand)?;
        text = carried;
    }
    if !citing.is_empty() {
        notes.push(format!("{path}: its `record` stem now cites `{to}`"));
    }
    if lines > 0 {
        notes.push(format!("{path}: its text now points to `{to}`"));
    }
    Ok(Some(text))
}

/// Plans the rewrite of everything that names the record `from`, so that it names `to`.
/// The records `from` and `to` themselves are left to the caller. `ids` are the records
/// that the store holds once the caller is done.
///
/// Fails, with nothing written, when a record would get an error that it does not have
/// now, such as a size over the limit.
pub(crate) fn plan(
    store: &Store,
    files: &[RecordFile],
    from: &str,
    to: &str,
    ids: &BTreeSet<&str>,
    today: Date,
) -> Result<Rewrite, Error> {
    let mut rewrite = Rewrite::default();
    for file in files
        .iter()
        .filter(|file| file.file_id != from && file.file_id != to)
    {
        let Some(text) = repointed_record(store, file, from, to, &mut rewrite.notes)? else {
            continue;
        };
        let after = RecordFile::from_bytes(file.file_id.clone(), text.as_bytes());
        // A quote of a tracked file is compared once that file is rewritten too.
        let errors: Vec<_> = content::introduced(store.root(), ids, Some(file), &after, today)?
            .into_iter()
            .filter(|finding| finding.check != Check::SourceDrift)
            .collect();
        if !errors.is_empty() {
            return Err(content::refusal(
                &format!(
                    "nothing was changed: {} would no longer pass `epistem check`",
                    file.rel_path()
                ),
                &errors,
            ));
        }
        rewrite.records.push((file.file_id.clone(), text));
    }

    let mut lines: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    for pointer in pointers::scan(store.root(), false, &[])? {
        if pointer.id == from {
            lines.entry(pointer.path).or_default().insert(pointer.line);
        }
    }
    for (path, numbers) in &lines {
        let Ok(text) = fs::read_to_string(store.root().join(path)) else {
            rewrite.notes.push(format!(
                "{path} could not be read as text: change the pointer to `{}` by hand",
                record_rel_path(to)
            ));
            continue;
        };
        let rewritten: String = text
            .split_inclusive('\n')
            .enumerate()
            .map(|(index, line)| {
                numbers
                    .contains(&(index + 1))
                    .then(|| pointers::repointed(line, from, to))
                    .flatten()
                    .unwrap_or_else(|| line.to_owned())
            })
            .collect();
        let count = numbers.len();
        let now_name = if count == 1 {
            "pointer now names"
        } else {
            "pointers now name"
        };
        rewrite
            .notes
            .push(format!("{path}: {count} {now_name} `{to}`"));
        rewrite.files.push((path.clone(), rewritten));
    }
    let paths: BTreeSet<&str> = rewrite
        .files
        .iter()
        .map(|(path, _)| path.as_str())
        .collect();
    rewrite.quoting = matching_quotes(store, files, &paths);
    Ok(rewrite)
}

impl Rewrite {
    /// Writes the planned records and files. Returns a line for each `source` stem that
    /// matched a rewritten file before and does not match it now.
    pub(crate) fn write(&self, store: &Store) -> Result<Vec<String>, Error> {
        for (id, text) in &self.records {
            store.write(id, text)?;
        }
        for (path, text) in &self.files {
            store::replace_file(&store.root().join(path), text)?;
        }
        if self.quoting.is_empty() {
            return Ok(Vec::new());
        }
        let files = store.load()?;
        let mut drifted = Vec::new();
        for (id, number) in &self.quoting {
            let stem = files
                .iter()
                .find(|file| file.file_id == *id)
                .and_then(|file| file.stems().get(number - 1));
            let Some(stem) = stem else { continue };
            let matches = state::source_drift(store.root(), store.root(), stem)
                .is_ok_and(|drift| drift.is_empty());
            if !matches {
                drifted.push(format!(
                    "{}: {} quotes a line that was rewritten: quote it again with `epistem stem refresh {id} {number} lines=<n>-<m>`",
                    record_rel_path(id),
                    stem.label(number - 1)
                ));
            }
        }
        Ok(drifted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointers_are_rewritten_line_by_line_with_their_line_endings() {
        let text = "See epistem/a.md.\r\nAnd \"epistem/a.md\" is data.\r\n[why](../epistem/a.md)";
        let (rewritten, lines) = repoint_text(text, "a", "b");
        assert_eq!(
            rewritten,
            "See epistem/b.md.\r\nAnd \"epistem/a.md\" is data.\r\n[why](../epistem/b.md)"
        );
        assert_eq!(lines, 2);
        assert_eq!(repoint_text("nothing here\n", "a", "b").1, 0);
    }
}
