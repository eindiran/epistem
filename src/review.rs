//! `epistem list --review`: the records that give a reason to read them again, so that a
//! store can be pruned by someone who reads them. It deletes and merges nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;

use jiff::civil::Date;

use crate::content;
use crate::error::Error;
use crate::pointers;
use crate::provenance::Provenance;
use crate::record::Confidence;
use crate::record::Stem;
use crate::state::{self, Assessment, State};
use crate::store::{RecordFile, Store, record_rel_path};

/// The last line of a review that lists anything.
const CLOSING: &str = "Each line is a reason to read the record again, not a verdict. Delete or merge a record only after reading it.";

/// The record ids that something names: a tracked file outside the store other than
/// `AGENTS.md`, whose index names every record, or another record, in a `record` stem or
/// in its text. Each id maps to the records that name it. What counts as naming a record
/// is what `dangling-pointer` takes for a pointer.
fn pointers(
    store: &Store,
    files: &[RecordFile],
) -> Result<BTreeMap<String, BTreeSet<String>>, Error> {
    let mut named: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    // No path is left out: one that the check does not search can name a record too.
    for pointer in pointers::scan(store.root(), false, &[])? {
        named.entry(pointer.id).or_default().insert(String::new());
    }
    for file in files {
        let mut cited: BTreeSet<&str> = file.stems().iter().filter_map(state::premise).collect();
        cited.extend(file.text.lines().flat_map(pointers::pointed));
        for id in cited.into_iter().filter(|id| *id != file.file_id) {
            named
                .entry(id.to_owned())
                .or_default()
                .insert(file.file_id.clone());
        }
    }
    Ok(named)
}

/// The stems of a record as evidence, without their dates, so that two records holding
/// the same evidence compare equal. A `record` stem is left out: two conclusions may rest
/// on one premise.
fn evidence(file: &RecordFile) -> Vec<(usize, Stem)> {
    file.stems()
        .iter()
        .enumerate()
        .filter(|(_, stem)| stem.provenance != Some(Provenance::Record))
        .map(|(index, stem)| {
            let mut stem = stem.clone();
            stem.fields.remove("observed");
            stem.fields.remove("expires");
            (index, stem)
        })
        .collect()
}

/// The reasons to read each record again, by record id. Records with none are left out.
fn reasons(
    store: &Store,
    files: &[RecordFile],
    assessments: &[Assessment],
) -> Result<Vec<(usize, Vec<String>)>, Error> {
    let named = pointers(store, files)?;
    let cited: Vec<Vec<(usize, Stem)>> = files.iter().map(evidence).collect();
    let mut found = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let mut lines = Vec::new();
        let assessment = &assessments[index];
        match assessment.state {
            State::Hypothesis | State::NeedsRecheck | State::Invalid => {
                let state = match assessment.state {
                    State::NeedsRecheck => "needs a recheck",
                    State::Invalid => "invalid",
                    _ => "",
                };
                for reason in &assessment.reasons {
                    lines.push(if state.is_empty() {
                        reason.clone()
                    } else {
                        // The hint at the end says how to recheck, which `show` gives.
                        let reason = reason.split(": run ").next().unwrap_or(reason);
                        let reason = reason.split(": quote ").next().unwrap_or(reason);
                        format!("{state}: {reason}")
                    });
                }
            }
            State::Supported => {}
        }
        if file.record().and_then(|record| record.confidence) == Some(Confidence::Low) {
            lines.push("low confidence".to_owned());
        }
        if !named.contains_key(&file.file_id) {
            lines.push(format!(
                "nothing names `{}`: no code, doc, or record points to it",
                record_rel_path(&file.file_id)
            ));
        }
        for (number, stem) in &cited[index] {
            let others: Vec<String> = files
                .iter()
                .enumerate()
                .filter(|(other, _)| {
                    *other != index && cited[*other].iter().any(|(_, theirs)| theirs == stem)
                })
                .map(|(_, other)| format!("`{}`", other.file_id))
                .collect();
            if !others.is_empty() {
                lines.push(format!(
                    "{} holds the same evidence as a stem of {}: check that they are not one finding",
                    stem.label(*number),
                    others.join(", ")
                ));
            }
        }
        if !lines.is_empty() {
            found.push((index, lines));
        }
    }
    // The records with the most reasons first, then in id order.
    found.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(&b.0)));
    Ok(found)
}

/// Prints the review: each record with a reason to read it again, under its list line.
/// Prints nothing when no record has one.
pub(crate) fn review(store: &Store, today: Date, out: &mut dyn Write) -> Result<(), Error> {
    let files = store.load()?;
    let assessments = content::states(store.root(), &files, today)?;
    let found = reasons(store, &files, &assessments)?;
    if found.is_empty() {
        return Ok(());
    }
    for (index, lines) in &found {
        let line = crate::show::list_line(&files[*index], &assessments[*index]);
        writeln!(out, "{line}").map_err(Error::Output)?;
        for reason in lines {
            writeln!(out, "  - {reason}").map_err(Error::Output)?;
        }
    }
    writeln!(out, "{CLOSING}").map_err(Error::Output)
}
