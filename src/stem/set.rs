//! `epistem stem set`: changes fields of a stem where it stands, for what a recheck does
//! not cover: a `run` that was written wrong, an `expires` for evidence that cannot
//! change, a `url` that moved.

use std::collections::BTreeMap;
use std::io::Write;

use jiff::civil::Date;

use super::{
    Cited, digest, edited, holds, invalid, is_committed, judge_again, listed, load, parse_pairs,
    pin_commit, refuse_new_errors, say, tidy, without_dot_prefix, written,
};
use crate::content;
use crate::edit::{Change, Table};
use crate::error::Error;
use crate::provenance::{Provenance, field_kind};
use crate::record::{self, Stem};
use crate::state;
use crate::store::{Store, record_rel_path};

/// The fields that `name=value` arguments give for stem `number` of the record `id`.
/// Fails for what is not a field to set.
fn given_fields(
    id: &str,
    number: usize,
    pairs: &[String],
) -> Result<BTreeMap<String, String>, Error> {
    let (mut fields, lines) = parse_pairs(pairs)?;
    if lines.is_some() {
        return Err(invalid(format!(
            "`lines=` quotes a file again, which is a recheck: `epistem stem refresh {id} {number} lines=<n>-<m>`"
        )));
    }
    if fields.is_empty() {
        return Err(invalid(
            "nothing to change: give the fields as name=value".to_owned(),
        ));
    }
    if let Some(name) = fields.keys().find(|name| field_kind(name).is_none()) {
        return Err(invalid(format!("`{name}` is not a field of a stem")));
    }
    if let Some((name, _)) = fields.iter().find(|(_, value)| value.is_empty()) {
        return Err(invalid(format!(
            "`{name}=` has no value. A field cannot be taken out of a stem: remove the stem and add it again"
        )));
    }
    if let Some(path) = fields.get_mut("path") {
        *path = without_dot_prefix(path).to_owned();
    }
    Ok(fields)
}

/// Fills in what the writer left to the command for `stem`: the full id of a `rev`, the
/// digest for `sha256=auto`, and output without the whitespace at its line ends. Fails
/// for a `path` that no commit can hold. `not_changed` says what was not done.
fn complete(
    store: &Store,
    stem: &Stem,
    fields: &mut BTreeMap<String, String>,
    not_changed: &str,
) -> Result<(), Error> {
    let pinned = stem.text("rev").is_some() || fields.contains_key("rev");
    if fields.contains_key("rev") {
        pin_commit(store, fields)?;
    } else if stem.provenance == Some(Provenance::Source)
        && !pinned
        && let Some(cited) = fields.get("path")
        && record::stays_inside(cited)
        && let Some(reason) = content::uncommittable_reason(store.root(), cited)?
    {
        // Refused before the file is read: it may be outside the repository.
        return Err(invalid(format!("{not_changed}: {reason}")));
    }
    if fields.get("sha256").map(String::as_str) == Some("auto") {
        let field = |name: &str| {
            fields
                .get(name)
                .map(String::as_str)
                .or_else(|| stem.text(name))
        };
        let cited = Cited::new(field("rev"), field("path"))
            .filter(|cited| !matches!(cited, Cited::Message(_)))
            .ok_or_else(|| invalid("`sha256=auto` needs a stem with a `path`".to_owned()))?;
        let computed = digest(store, cited)?;
        fields.insert("sha256".to_owned(), computed);
    }
    if stem.provenance == Some(Provenance::Command)
        && let Some(output) = fields.get_mut("output")
    {
        *output = tidy(output);
    }
    Ok(())
}

/// Sets fields of stem `number`, counted from 1, of the record `id` from `name=value`
/// arguments. The stem keeps its number and its other fields.
///
/// Nothing is written when the stem would then fail `epistem check` in a way it does not
/// fail now: a `source` stem's quote has to be in the file at a new `path`.
pub(crate) fn set(
    store: &Store,
    id: &str,
    number: usize,
    pairs: &[String],
    today: Date,
    out: &mut dyn Write,
) -> Result<(), Error> {
    let mut fields = given_fields(id, number, pairs)?;

    let _lock = store.lock()?;
    let (text, before) = load(store, id)?;
    let path = record_rel_path(id);
    let stems = &before.record.stems;
    let Some(stem) = number.checked_sub(1).and_then(|index| stems.get(index)) else {
        return Err(invalid(format!(
            "{path} has no stem {number}: its stems are numbered from 1 to {}",
            stems.len()
        )));
    };
    let label = stem.label(number - 1);
    let not_changed = format!("{label} of {path} was not changed");

    complete(store, stem, &mut fields, &not_changed)?;

    let changes: Vec<Change> = fields
        .iter()
        .map(|(name, value)| Change::Set {
            table: Table::Stem(number),
            name: name.clone(),
            value: written(name, value),
        })
        .collect();
    let count = stems.len();
    let (edited, parsed) = edited(id, &text, &changes, |record| record.stems.len() == count)?;
    // The findings name the field at fault, so they come before the test that the stem
    // reads back as given.
    refuse_new_errors(store, id, &edited, today, &not_changed)?;
    let after = &parsed.record.stems;
    let others_kept = stems
        .iter()
        .zip(after)
        .enumerate()
        .all(|(index, (was, now))| index == number - 1 || was == now);
    let set = &after[number - 1];
    if !others_kept || !fields.iter().all(|(name, value)| holds(set, name, value)) {
        return Err(Error::Record {
            path,
            message: "the stem did not read back as it was given: change it by hand".to_owned(),
        });
    }
    // Asked before the write, so that a command that fails has written nothing.
    let judge = before.record.confidence.is_some()
        && state::evidence(stems) != state::evidence(after)
        && (before.record.judged.is_some() || is_committed(store, id)?);
    store.write(id, &edited)?;

    let names: Vec<String> = fields.keys().map(|name| format!("`{name}`")).collect();
    say(out, &format!("set {} of {label} of {path}", listed(&names)))?;
    if judge {
        say(out, &judge_again(id))?;
    }
    Ok(())
}
