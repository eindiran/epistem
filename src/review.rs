//! `epistem list --review`: the records that give a reason to read them again, so that a
//! store can be pruned by someone who reads them. It deletes and merges nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;

use jiff::civil::Date;

use crate::error::Error;
use crate::git;
use crate::provenance::Provenance;
use crate::record::Confidence;
use crate::record::Stem;
use crate::state::{self, State};
use crate::store::{AGENTS_FILE, RecordFile, STORE_DIR, Store, record_rel_path};

/// The last line of a review that lists anything.
const CLOSING: &str = "Each line is a reason to read the record again, not a verdict. Delete or merge a record only after reading it.";

/// The record ids that something names as `epistem/<id>.md`: a tracked file outside the
/// store other than `AGENTS.md`, whose index names every record, or another record's
/// text. Each id maps to the records that name it.
fn pointers(
    store: &Store,
    files: &[RecordFile],
) -> Result<BTreeMap<String, BTreeSet<String>>, Error> {
    let mut named: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let pattern = format!("{STORE_DIR}/[a-z0-9-]+\\.md");
    let store_spec = format!(":(exclude,top){STORE_DIR}/");
    let agents_spec = format!(":(exclude,top){AGENTS_FILE}");
    let args = [
        "grep",
        "-h",
        "-o",
        "-E",
        &pattern,
        "--",
        ".",
        &store_spec,
        &agents_spec,
    ];
    // git grep exits with 1 when nothing matches.
    let output = git::run(store.root(), &args)?;
    for found in output.stdout.lines() {
        if let Some(id) = id_in(found) {
            named
                .entry(id.to_owned())
                .or_default()
                .insert(String::new());
        }
    }
    for file in files {
        let mut cited: BTreeSet<&str> = file.stems().iter().filter_map(state::premise).collect();
        let mut rest = file.text.as_str();
        while let Some(start) = rest.find(&format!("{STORE_DIR}/")) {
            rest = &rest[start..];
            let end = rest.find(".md").map_or(rest.len(), |end| end + 3);
            if let Some(id) = id_in(&rest[..end]) {
                cited.insert(id);
            }
            rest = &rest[STORE_DIR.len() + 1..];
        }
        for id in cited.into_iter().filter(|id| *id != file.file_id) {
            named
                .entry(id.to_owned())
                .or_default()
                .insert(file.file_id.clone());
        }
    }
    Ok(named)
}

/// The id in a text of the form `epistem/<id>.md`.
fn id_in(text: &str) -> Option<&str> {
    let id = text
        .strip_prefix(STORE_DIR)?
        .strip_prefix('/')?
        .strip_suffix(".md")?;
    crate::record::is_slug(id).then_some(id)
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
    today: Date,
) -> Result<Vec<(usize, Vec<String>)>, Error> {
    let assessments = state::assess(store.root(), files, today);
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
    let assessments = state::assess(store.root(), &files, today);
    let found = reasons(store, &files, today)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_read_from_a_pointer() {
        assert_eq!(id_in("epistem/batch-limit.md"), Some("batch-limit"));
        assert_eq!(id_in("epistem/Not_A_Slug.md"), None);
        assert_eq!(id_in("epistem/.artifacts/x.md"), None);
        assert_eq!(id_in("docs/batch-limit.md"), None);
    }
}
