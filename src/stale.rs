//! `epistem list --stale`: every stem that is stale, or will be within a number of
//! days, each with the command line that rechecks it. It is the worklist for rechecking
//! a store, and it runs nothing: see the module documentation of [`crate::stem`].

use std::fs;
use std::io::Write;

use jiff::civil::Date;

use crate::date;
use crate::error::Error;
use crate::provenance::Provenance;
use crate::record::Stem;
use crate::state::{self, Cited};
use crate::store::Store;

/// The last line of a listing that names anything.
const CLOSING: &str = "Read each command line, then run it yourself: epistem runs none of them. A value in angle brackets is for you to fill in. A stem that reports a past event cannot be read again: give it a later date with `epistem stem set <id> <n> expires=<date>`.";

/// `run` as the left side of a pipe. In `a; b | c` only `b` is piped, and in
/// `cd dir && b | c` the `cd` also moves `c`, so a list of commands goes in a subshell. A
/// separator inside quotes counts too, since the subshell does no harm there.
fn piped(run: &str) -> String {
    let is_list = [";", "&&", "||", " & ", "\n"]
        .iter()
        .any(|separator| run.contains(separator));
    if is_list {
        format!("( {run} )")
    } else {
        run.to_owned()
    }
}

/// The command line that rechecks stem `number` of the record `id`. `root` is where the
/// file of a `source` stem is looked for.
fn recheck_line(store: &Store, id: &str, number: usize, stem: &Stem) -> String {
    let refresh = format!("epistem stem refresh {id} {number}");
    match stem.provenance {
        Some(Provenance::Command) => {
            let run = stem.text("run").unwrap_or("<command>");
            format!("{} | {refresh}", piped(run))
        }
        Some(Provenance::Source) if state::holds_only_a_digest(stem) => {
            format!("{refresh} --accept")
        }
        Some(Provenance::Source) if stem.text("quote").is_none() => {
            "(no command: the claim rests on a text being absent, so read the claim again and correct the record)".to_owned()
        }
        Some(Provenance::Source) => {
            let gone = matches!(Cited::of(stem), Some(Cited::File(path))
                if fs::symlink_metadata(store.root().join(path)).is_err());
            if gone {
                format!("{refresh} path=<where the file is now>")
            } else {
                format!("{refresh} lines=<n>-<m>")
            }
        }
        Some(Provenance::Measurement) => format!("{refresh} value=<the value measured now>"),
        Some(Provenance::Message | Provenance::Post | Provenance::Document) => {
            let name = if stem.text("quote").is_none() && stem.text("reading").is_some() {
                "reading"
            } else {
                "quote"
            };
            format!("{refresh} {name}=<what it says now>")
        }
        Some(Provenance::Record) | None => String::new(),
    }
}

/// Whether only its writer can tell that `stem` is stale: it has no `expires`, and no
/// file or commit to be compared with.
fn is_undated(stem: &Stem) -> bool {
    stem.date("expires").is_none()
        && matches!(
            stem.provenance,
            Some(
                Provenance::Document
                    | Provenance::Measurement
                    | Provenance::Message
                    | Provenance::Post
                    | Provenance::Command
            )
        )
}

/// Prints every stale stem of the store, in record id order. With `within`, also the
/// stems that expire in that many days from `today`, and with `undated` the stems that
/// have no `expires` and so never become stale. Prints nothing when there are none.
pub(crate) fn stale(
    store: &Store,
    within: Option<u32>,
    undated: bool,
    today: Date,
    out: &mut dyn Write,
) -> Result<(), Error> {
    let files = store.load()?;
    let horizon = within
        .and_then(|days| i32::try_from(days).ok())
        .and_then(|days| date::days_after(today, days));
    let mut printed = false;
    for file in &files {
        let id = file.file_id.as_str();
        for (index, stem) in file.stems().iter().enumerate() {
            let number = index + 1;
            let mut reasons: Vec<String> = Vec::new();
            if let Some(reason) = state::expiry_reason(id, number, stem, today) {
                reasons.push(reason.text);
            } else if let (Some(horizon), Some(expires)) = (horizon, stem.date("expires"))
                && expires <= horizon
            {
                reasons.push(format!("{}: expires on {expires}", stem.label(index)));
            }
            if stem.provenance == Some(Provenance::Source)
                // A stem that cannot be compared, as in a shallow clone, is not known to
                // be stale. `epistem check` reports it.
                && let Ok(drift) = state::drift_reasons(store.root(), store.root(), id, number, stem)
            {
                reasons.extend(drift.into_iter().map(|reason| reason.text));
            }
            if reasons.is_empty() && undated && is_undated(stem) {
                let observed = stem.text("observed").map_or_else(
                    || "on no recorded day".to_owned(),
                    |day| format!("on {day}"),
                );
                reasons.push(format!(
                    "{}: observed {observed}, and never expires",
                    stem.label(index)
                ));
            }
            if reasons.is_empty() {
                continue;
            }
            for reason in &reasons {
                writeln!(out, "{id} {reason}").map_err(Error::Output)?;
            }
            writeln!(out, "  {}", recheck_line(store, id, number, stem)).map_err(Error::Output)?;
            printed = true;
        }
    }
    if printed {
        writeln!(out, "{CLOSING}").map_err(Error::Output)?;
    }
    Ok(())
}
