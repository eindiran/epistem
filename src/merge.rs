//! `epistem merge`: moves the evidence of one record into another that states the same
//! finding, rewrites what named the first, and removes it.

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;

use jiff::civil::Date;

use crate::content;
use crate::edit::{self, Change};
use crate::error::Error;
use crate::finding::Check;
use crate::record::{Record, Scope, Stem};
use crate::references;
use crate::remove::reindex;
use crate::state;
use crate::stem;
use crate::store::{self, Store, record_rel_path};

/// `stem` without its dates, as two records hold the same evidence.
fn undated(stem: &Stem) -> Stem {
    let mut stem = stem.clone();
    stem.fields.remove("observed");
    stem.fields.remove("expires");
    stem
}

/// Which stems of the merged record move to the other one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Moved {
    /// Every stem that the other record does not hold already.
    All,
    /// Only the stems with these numbers, counted from 1. None when the list is empty.
    Only(Vec<usize>),
}

impl Moved {
    /// Parses the value of `--stems`: `none`, or numbers joined by commas.
    pub(crate) fn parse(text: &str) -> Result<Self, Error> {
        if text == "none" {
            return Ok(Self::Only(Vec::new()));
        }
        text.split(',')
            .map(|number| number.trim().parse::<usize>().ok().filter(|n| *n >= 1))
            .collect::<Option<Vec<usize>>>()
            .map(Self::Only)
            .ok_or_else(|| {
                Error::Invalid(format!(
                    "`--stems {text}` is not `none` or stem numbers joined by commas, such as 1,3"
                ))
            })
    }
}

/// The stems of a merged record by what happens to them.
struct Selection<'a> {
    moved: Vec<&'a Stem>,
    /// How many stems the other record held already.
    repeated: usize,
    /// How many stems were not chosen to move.
    left: usize,
}

impl Selection<'_> {
    /// `1 stem moved, 2 stems that it already held left out, 1 stem not moved`.
    fn summary(&self) -> String {
        let stems = |count: usize| if count == 1 { "stem" } else { "stems" };
        let mut parts = vec![format!(
            "{} {} moved",
            self.moved.len(),
            stems(self.moved.len())
        )];
        if self.repeated > 0 {
            parts.push(format!(
                "{} {} that it already held left out",
                self.repeated,
                stems(self.repeated)
            ));
        }
        if self.left > 0 {
            parts.push(format!("{} {} not moved", self.left, stems(self.left)));
        }
        parts.join(", ")
    }
}

/// Sorts the stems of the merged record, `from`, for a merge into the record `into`,
/// which holds the stems `held`.
fn select<'a>(from: &'a [Stem], held: &[Stem], into: &str, chosen: &Moved) -> Selection<'a> {
    let mut held: Vec<Stem> = held.iter().map(undated).collect();
    let mut selection = Selection {
        moved: Vec::new(),
        repeated: 0,
        left: 0,
    };
    for (index, stem) in from.iter().enumerate() {
        // A stem that cites the target would make it cite itself.
        if state::premise(stem) == Some(into) {
            continue;
        }
        if matches!(chosen, Moved::Only(numbers) if !numbers.contains(&(index + 1))) {
            selection.left += 1;
            continue;
        }
        let bare = undated(stem);
        if held.contains(&bare) {
            selection.repeated += 1;
        } else {
            held.push(bare);
            selection.moved.push(stem);
        }
    }
    selection
}

/// The text of the record `into` once it holds the stems that `selection` moves and no
/// longer cites the record `id`, and whether its evidence changed. Fails when the
/// record would then have an error that it does not have now.
fn merged_text(
    store: &Store,
    id: &str,
    into: &str,
    target: (&str, &Record),
    selection: &Selection,
    today: Date,
) -> Result<(String, bool), Error> {
    let (text, record) = target;
    let path = record_rel_path(id);
    let into_path = record_rel_path(into);
    // The target no longer cites the merged record: it holds that record's evidence.
    let cited: Vec<usize> = record
        .stems
        .iter()
        .enumerate()
        .filter(|(_, stem)| state::premise(stem) == Some(id))
        .map(|(index, _)| index + 1)
        .collect();
    let mut changes: Vec<Change> = cited
        .iter()
        .rev()
        .map(|number| Change::RemoveStem(*number))
        .collect();
    for stem in &selection.moved {
        changes.push(Change::AppendStem(stem::as_written(stem)?));
    }
    let expected = record.stems.len() - cited.len() + selection.moved.len();
    let (edited, _) = edit::apply(text, into, &changes, |edited| {
        edited.stems.len() == expected
    })
    .map_err(|message| Error::Record {
        path: into_path.clone(),
        message,
    })?;
    let (edited, _) = references::repoint_text(&edited, id, into);
    let errors = stem::new_errors(store, into, &edited, today)?;
    if !errors.is_empty() {
        let not_merged = format!("{path} was not merged into {into_path}");
        // The two records together are often over the size of one.
        let what = if errors.iter().any(|finding| finding.check == Check::Budget) {
            format!(
                "{not_merged}. Move only the stems that the one finding needs, as in `epistem merge {id} --into {into} --stems <n>,<n>` or `--stems none`, or take stems out of {into_path} first"
            )
        } else {
            not_merged
        };
        return Err(content::refusal(&what, &errors));
    }
    Ok((edited, !changes.is_empty()))
}

/// Merges the record `id` into the record `into`: the stems of `id` that `chosen` selects
/// and `into` does not hold are added to `into`, everything that named `id` names
/// `into`, and `id` is removed. The body of `into` stays as it is, and the body of `id`
/// is printed, so that the writer can state the one finding with `epistem revise`.
///
/// Nothing is written when a record would then fail `epistem check` in a way it does not
/// fail now, as when the merged record is over its size limit.
pub(crate) fn merge(
    store: &Store,
    id: &str,
    into: &str,
    chosen: &Moved,
    today: Date,
    out: &mut dyn Write,
) -> Result<(), Error> {
    let _lock = store.lock()?;
    let (_, from) = stem::load(store, id)?;
    let (target_text, target) = stem::load(store, into)?;
    let path = record_rel_path(id);
    let into_path = record_rel_path(into);
    if id == into {
        return Err(Error::Invalid(format!(
            "{path} cannot be merged into itself"
        )));
    }
    let not_merged = format!("{path} was not merged into {into_path}");
    // An invalid field is not among the fields of a parsed stem, and would be lost.
    if from.issues.iter().any(|issue| issue.scope == Scope::Stem) {
        return Err(Error::Invalid(format!(
            "{not_merged}: a stem of {path} is invalid. Fix what `epistem check` reports there first"
        )));
    }
    if let Moved::Only(numbers) = chosen
        && let Some(number) = numbers
            .iter()
            .find(|number| **number > from.record.stems.len())
    {
        return Err(Error::Invalid(format!(
            "{not_merged}: {path} has no stem {number}"
        )));
    }
    store::require_writable(&store.agents_path())?;

    let selection = select(&from.record.stems, &target.record.stems, into, chosen);
    let (edited, evidence_changed) = merged_text(
        store,
        id,
        into,
        (&target_text, &target.record),
        &selection,
        today,
    )?;
    let files = store.load()?;
    let ids: BTreeSet<&str> = files
        .iter()
        .map(|file| file.file_id.as_str())
        .filter(|other| *other != id)
        .collect();
    let rewrite = references::plan(store, &files, id, into, &ids, today)?;

    store.write(into, &edited)?;
    let drifted = rewrite.write(store)?;
    let full = store.record_path(id)?;
    fs::remove_file(&full).map_err(|source| Error::Write { path: full, source })?;

    let say = |out: &mut dyn Write, line: &str| writeln!(out, "{line}").map_err(Error::Output);
    say(
        out,
        &format!("merged {path} into {into_path}: {}", selection.summary()),
    )?;
    for note in rewrite.notes.iter().chain(&drifted) {
        say(out, note)?;
    }
    reindex(store, out)?;
    say(
        out,
        &format!("The body of {into_path} is as it was. {path} said:"),
    )?;
    say(out, "")?;
    for line in from.record.body.lines() {
        say(out, &format!("    {line}"))?;
    }
    say(out, "")?;
    say(
        out,
        &format!(
            "State the one finding with `epistem revise {into} --claim <claim> --reason <reason>`."
        ),
    )?;
    // A merge that moved no stem left the evidence of the record as it was judged.
    if target.record.confidence.is_some() && evidence_changed {
        say(out, &stem::judge_again(into))?;
    }
    Ok(())
}
