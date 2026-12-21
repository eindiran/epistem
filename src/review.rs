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

/// How alike two records have to read for the review to name them together: the cosine
/// of their weighted word counts. What the value found in a store is in
/// epistem/cleanup-review-signals-tried.md
const ALIKE: f64 = 0.35;

/// Words that say nothing about what a record is about.
const COMMON: [&str; 40] = [
    "the", "and", "for", "with", "that", "this", "from", "its", "which", "has", "have", "when",
    "then", "than", "into", "after", "before", "over", "under", "not", "does", "did", "can",
    "only", "also", "each", "one", "two", "are", "was", "were", "but", "any", "all", "per", "what",
    "how", "why", "whether", "where",
];

/// The words of `text` that can tell one subject from another, in lower case. A name
/// such as `stem.rs` or `annex-ignore` is one word.
fn words(text: &str) -> impl Iterator<Item = String> {
    let inside = |character: char| character.is_alphanumeric() || "_.-".contains(character);
    text.split(move |character: char| !inside(character))
        .map(|word| word.trim_matches(|character: char| !character.is_alphanumeric()))
        .filter(|word| word.chars().count() > 2)
        .map(str::to_lowercase)
        .filter(|word| !COMMON.contains(&word.as_str()))
}

/// How often each word is in the topic and the claim of a record. The topic counts
/// twice, since it is the writer's own summary. The reason for the confidence is left
/// out: records of one session give their reasons in the same words.
fn word_counts(file: &RecordFile) -> BTreeMap<String, u32> {
    let mut counts = BTreeMap::new();
    let Some(record) = file.record() else {
        return counts;
    };
    let claim = record.body.split("\n\n").next().unwrap_or_default();
    for word in words(&record.topic)
        .chain(words(&record.topic))
        .chain(words(claim))
    {
        *counts.entry(word).or_default() += 1;
    }
    counts
}

/// For each record, the records that read like it: their topics and claims use the same
/// uncommon words. A word weighs less the more records use it, so the words that a whole
/// store shares do not make its records alike.
fn alike(files: &[RecordFile]) -> Vec<Vec<usize>> {
    let counts: Vec<BTreeMap<String, u32>> = files.iter().map(word_counts).collect();
    let mut used_by: BTreeMap<&str, u32> = BTreeMap::new();
    for record in &counts {
        for word in record.keys() {
            *used_by.entry(word).or_default() += 1;
        }
    }
    let records = f64::from(u32::try_from(files.len()).unwrap_or(u32::MAX));
    let weighted: Vec<BTreeMap<&str, f64>> = counts
        .iter()
        .map(|record| {
            let mut weights: BTreeMap<&str, f64> = record
                .iter()
                .map(|(word, count)| {
                    let rarity = (records / f64::from(used_by[word.as_str()])).ln();
                    (word.as_str(), f64::from(*count) * rarity)
                })
                .collect();
            let length = weights
                .values()
                .map(|weight| weight * weight)
                .sum::<f64>()
                .sqrt();
            if length > 0.0 {
                for weight in weights.values_mut() {
                    *weight /= length;
                }
            }
            weights
        })
        .collect();
    let mut found = vec![Vec::new(); files.len()];
    for first in 0..files.len() {
        for second in first + 1..files.len() {
            let cosine: f64 = weighted[first]
                .iter()
                .filter_map(|(word, weight)| Some(weight * weighted[second].get(word)?))
                .sum();
            if cosine >= ALIKE {
                found[first].push(second);
                found[second].push(first);
            }
        }
    }
    found
}

/// The reasons to read each record again, by record id. Records with none are left out.
fn reasons(
    store: &Store,
    files: &[RecordFile],
    assessments: &[Assessment],
) -> Result<Vec<(usize, Vec<String>)>, Error> {
    let named = pointers(store, files)?;
    let cited: Vec<Vec<(usize, Stem)>> = files.iter().map(evidence).collect();
    let alike = alike(files);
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
                // Without the hint that says how to recheck, which `show` gives.
                for reason in &assessment.reasons {
                    lines.push(if state.is_empty() {
                        reason.text.clone()
                    } else {
                        format!("{state}: {}", reason.text)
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
        if !alike[index].is_empty() {
            let others: Vec<String> = alike[index]
                .iter()
                .map(|other| format!("`{}`", files[*other].file_id))
                .collect();
            lines.push(format!(
                "reads like {}: check that each states its own finding, and that neither replaces the other",
                others.join(", ")
            ));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::testing::record;

    #[test]
    fn words_keep_names_whole_and_leave_out_common_words() {
        let found: Vec<String> =
            words("The `stem.rs` file, and annex-ignore (set by init).").collect();
        assert_eq!(found, ["stem.rs", "file", "annex-ignore", "set", "init"]);
    }

    #[test]
    fn records_that_share_uncommon_words_read_alike() {
        let files = [
            record(
                "a",
                "the batch size limit of the queue",
                "",
                "A batch in the queue holds at most 50 jobs.",
            ),
            record(
                "b",
                "how many jobs a queue batch holds",
                "",
                "The queue takes a batch of at most 50 jobs.\n\nLow: read once.",
            ),
            record(
                "c",
                "the retry delay",
                "",
                "A failed request is retried after 30 seconds.\n\nLow: read once.",
            ),
            record(
                "d",
                "the color of the status light",
                "",
                "The light is green while the service runs.\n\nLow: read once.",
            ),
        ];
        assert_eq!(alike(&files), [vec![1], vec![0], vec![], vec![]]);
        // The reasons, which c and d give in the same words, are not compared.
        assert!(word_counts(&files[2]).keys().all(|word| word != "read"));
    }
}
