//! `epistem stem refresh`: checks a stem against what is true now and records what it
//! finds.

use std::io::Write;

use jiff::civil::Date;

use super::{
    Input, Lines, asks_for_judgment, bad_lines, digest, invalid, is_committed, judge_again, load,
    quote_lines, read_cited, repeated_quote, save, say, tidy,
};
use crate::date;
use crate::edit::Change;
use crate::error::Error;
use crate::git;
use crate::provenance::{DEFAULT_EXPIRY_DAYS, Provenance};
use crate::record::{self, Record, Stem};
use crate::spelling;
use crate::state::{self, Cited};
use crate::store::{Store, record_rel_path};

/// Whether the judgment of `record` covers its stems as they are: the digest that
/// `epistem assess` wrote matches them, or, in a record without one, they are the stems
/// that `HEAD` holds. A record that no commit holds was given its confidence with its
/// stems.
fn judgment_covers(store: &Store, id: &str, record: &Record) -> Result<bool, Error> {
    if let Some(judged) = &record.judged {
        return Ok(*judged == state::evidence_digest(&record.stems));
    }
    let Some(text) = git::file_at(store.root(), "HEAD", &record_rel_path(id))? else {
        return Ok(true);
    };
    Ok(record::parse(&text, id)
        .is_ok_and(|head| state::evidence(&head.record.stems) == state::evidence(&record.stems)))
}

/// `text` with each Markdown link `[label](target)` replaced by its label.
fn without_links(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let link = after.find(']').and_then(|close| {
            let target = after[close + 1..].strip_prefix('(')?;
            let end = target.find(')')?;
            Some((&after[..close], &target[end + 1..]))
        });
        if let Some((label, remainder)) = link {
            plain.push_str(&rest[..open]);
            plain.push_str(label);
            rest = remainder;
        } else {
            plain.push_str(&rest[..=open]);
            rest = after;
        }
    }
    plain.push_str(rest);
    plain
}

/// Says on `out` when `old` and `new` are the same text once each Markdown link is
/// replaced by its label. A link added to a quoted line is the common small difference,
/// and the diff alone does not show that nothing else changed.
fn say_if_only_links_differ(
    out: &mut dyn Write,
    label: &str,
    old: &str,
    new: &str,
) -> Result<(), Error> {
    if state::normalize(&without_links(old)) == state::normalize(&without_links(new)) {
        say(
            out,
            &format!("{label}: the two differ only in Markdown links"),
        )?;
    }
    Ok(())
}

/// The table of a longest common subsequence has one cell per pair of lines. Past this
/// size the two texts are printed whole, one after the other.
const MAX_DIFF_CELLS: usize = 4_000_000;

/// The lines of `old` and `new`, each marked as removed (`-`), added (`+`), or kept.
fn diff(old: &str, new: &str) -> Vec<String> {
    let old: Vec<&str> = old.lines().collect();
    let new: Vec<&str> = new.lines().collect();
    if old.len().saturating_mul(new.len()) > MAX_DIFF_CELLS {
        return old
            .iter()
            .map(|line| format!("- {line}"))
            .chain(new.iter().map(|line| format!("+ {line}")))
            .collect();
    }
    // common[i][j] is the length of the longest common subsequence of old[i..] and
    // new[j..].
    let mut common = vec![vec![0_usize; new.len() + 1]; old.len() + 1];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            common[i][j] = if old[i] == new[j] {
                common[i + 1][j + 1] + 1
            } else {
                common[i + 1][j].max(common[i][j + 1])
            };
        }
    }
    let mut lines = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < old.len() || j < new.len() {
        if i < old.len() && j < new.len() && old[i] == new[j] {
            lines.push(format!("  {}", old[i]));
            i += 1;
            j += 1;
        } else if j == new.len() || (i < old.len() && common[i + 1][j] >= common[i][j + 1]) {
            lines.push(format!("- {}", old[i]));
            i += 1;
        } else {
            lines.push(format!("+ {}", new[j]));
            j += 1;
        }
    }
    lines
}

#[derive(Debug)]
pub(crate) struct Refresh<'a> {
    pub(crate) id: &'a str,
    /// The stem, counted from 1. `None` picks the record's only stem that can be
    /// refreshed.
    pub(crate) number: Option<usize>,
    /// Lines to quote again for a `source` stem, as `<n>` or `<n>-<m>`.
    pub(crate) lines: Option<&'a str>,
    pub(crate) accept: bool,
}

fn can_refresh(stem: &Stem) -> bool {
    matches!(
        stem.provenance,
        Some(Provenance::Command | Provenance::Source)
    )
}

/// The number of the stem to refresh, counted from 1.
fn pick(record: &Record, number: Option<usize>) -> Result<usize, Error> {
    if let Some(number) = number {
        let stem = number
            .checked_sub(1)
            .and_then(|index| record.stems.get(index))
            .ok_or_else(|| invalid(format!("the record has no stem {number}")))?;
        if !can_refresh(stem) {
            return Err(invalid(format!(
                "{} cannot be refreshed by a command: only `command` and `source` stems can",
                stem.label(number - 1)
            )));
        }
        return Ok(number);
    }
    let candidates: Vec<usize> = record
        .stems
        .iter()
        .enumerate()
        .filter(|(_, stem)| can_refresh(stem))
        .map(|(index, _)| index + 1)
        .collect();
    match candidates[..] {
        [one] => Ok(one),
        [] => Err(invalid(
            "the record has no `command` or `source` stem to refresh".to_owned(),
        )),
        _ => Err(invalid(format!(
            "the record has several stems that can be refreshed: give the number of one ({})",
            candidates
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

/// The dates of a stem observed again on `today`: `observed`, when the stem has one, and
/// `expires` moved to keep the period the stem had. A stem with `expires` alone gets the
/// default period. `expires` never moves back: a date far ahead, which no period after
/// `today` reaches or the calendar cannot hold, stays as it is.
fn redate(stem: &Stem, today: Date) -> Vec<(&'static str, String)> {
    let observed = stem.text("observed").and_then(date::parse);
    let mut dates = Vec::new();
    if observed.is_some() {
        dates.push(("observed", today.to_string()));
    }
    if let Some(expires) = stem.text("expires").and_then(date::parse) {
        let period = observed
            .and_then(|observed| date::days_between(observed, expires))
            .filter(|days| *days >= 0)
            .unwrap_or(DEFAULT_EXPIRY_DAYS);
        let moved = date::days_after(today, period).map_or(expires, |moved| moved.max(expires));
        dates.push(("expires", moved.to_string()));
    }
    dates
}

/// What rechecking a stem found: the fields to write into it, and whether its evidence
/// is the same as before.
struct Found {
    fields: Vec<(&'static str, String)>,
    confirmed: bool,
}

/// Compares a `command` stem with `new`, the output the command printed now. `None` when
/// the output differs and was not accepted, which is said on `out`.
fn recheck_command(
    stem: &Stem,
    label: &str,
    new: &str,
    accept: bool,
    out: &mut dyn Write,
) -> Result<Option<Found>, Error> {
    let old = stem.text("output").unwrap_or_default();
    let new = tidy(new);
    // A stem written before the whitespace was left out can still hold some.
    if tidy(old).trim_end() == new.trim_end() {
        say(out, &format!("{label}: the output is the same as recorded"))?;
        return Ok(Some(Found {
            fields: Vec::new(),
            confirmed: true,
        }));
    }
    say(out, &format!("{label}: the output differs from the record"))?;
    for line in diff(old, &new) {
        say(out, &line)?;
    }
    say_if_only_links_differ(out, label, old, &new)?;
    if !accept {
        say(
            out,
            "Nothing was changed. Run it again with `--accept` to record this output.",
        )?;
        return Ok(None);
    }
    Ok(Some(Found {
        fields: vec![("output", new)],
        confirmed: false,
    }))
}

/// Compares a `source` stem with its file, or quotes `lines` of the file again. `None`
/// when the file no longer matches and nothing can be recorded, which is said on `out`.
fn recheck_source(
    store: &Store,
    stem: &Stem,
    label: &str,
    lines: Option<&str>,
    accept: bool,
    out: &mut dyn Write,
) -> Result<Option<Found>, Error> {
    let cited = Cited::of(stem).ok_or_else(|| {
        invalid(format!(
            "{label} has neither a valid `path` nor a valid `rev`"
        ))
    })?;
    let name = cited.name();
    // Under another letter case the file opens on one file system and not on another,
    // so it is not read under the cited name.
    if let Cited::File(path) = cited
        && let Some(reason) = spelling::misspelled(store.root(), path)
    {
        return Err(invalid(format!("{label}: {reason}")));
    }
    let has_quote = stem.text("quote").is_some();
    let only_digest = state::holds_only_a_digest(stem);
    let mut fields = Vec::new();

    if let Some(lines) = lines {
        if only_digest {
            // The stem cites a file that its writer chose not to quote, which may not
            // be text at all.
            return Err(invalid(format!(
                "{label} holds a digest and no quote: record the new digest with `--accept`, not with `lines=`"
            )));
        }
        if !has_quote {
            return Err(invalid(format!(
                "{label} says that a text is absent and holds no quote, so `lines=` has nothing to replace"
            )));
        }
        let range = Lines::parse(lines).ok_or_else(|| bad_lines(lines))?;
        let new = quote_lines(store, cited, range)?;
        let old = stem.text("quote").unwrap_or_default();
        let confirmed = state::normalize(old) == state::normalize(&new);
        if confirmed {
            say(
                out,
                &format!("{label}: those lines of {name} are the quote"),
            )?;
        } else {
            say(out, &format!("{label}: the quote is replaced"))?;
            for line in diff(old, &new) {
                say(out, &line)?;
            }
            say_if_only_links_differ(out, label, old, &new)?;
        }
        if let Some(note) = repeated_quote(store, cited, &new)? {
            say(out, &note)?;
        }
        if !confirmed {
            fields.push(("quote", new));
        }
        let mut confirmed = confirmed;
        if let Some(recorded) = stem.text("sha256") {
            let actual = digest(store, cited)?;
            // A digest of the bytes as this checkout has them matches as well, and is
            // then left as it is.
            let same = actual.eq_ignore_ascii_case(recorded)
                || state::sha256_hex(&read_cited(store, cited)?).eq_ignore_ascii_case(recorded);
            if !same {
                // The file changed outside the quoted lines.
                confirmed = false;
                fields.push(("sha256", actual));
            }
        }
        return Ok(Some(Found { fields, confirmed }));
    }

    let drift = state::source_drift(store.root(), store.root(), stem)
        .map_err(|not_compared| invalid(format!("{label}: {}", not_compared.message)))?;
    if drift.is_empty() {
        say(out, &format!("{label}: {name} still matches"))?;
        return Ok(Some(Found {
            fields,
            confirmed: true,
        }));
    }
    for line in &drift {
        say(out, &format!("{label}: {line}"))?;
    }
    // A digest can be taken again from the file. A quote that left the file has to be
    // pointed at. A text that was absent and is there now leaves nothing to record.
    if has_quote {
        say(
            out,
            "Nothing was changed. Give `lines=<n>-<m>` to quote the lines as they are now.",
        )?;
        return Ok(None);
    }
    if !only_digest {
        say(
            out,
            "Nothing was changed. The claim rests on the text being absent: read it again and correct the record.",
        )?;
        return Ok(None);
    }
    if !accept {
        say(
            out,
            "Nothing was changed. Run it again with `--accept` to record the new digest.",
        )?;
        return Ok(None);
    }
    fields.push(("sha256", digest(store, cited)?));
    Ok(Some(Found {
        fields,
        confirmed: false,
    }))
}

/// Says what a refresh wrote: the new dates, the judgment date when it moved, and, after
/// evidence that differs, that the claim is to be checked against it. The difference
/// may be small, so the line does not say that the claim no longer holds.
fn say_what_changed(
    out: &mut dyn Write,
    id: &str,
    stem: &Stem,
    assessed: Option<Date>,
    confirmed: bool,
) -> Result<(), Error> {
    if let Some(observed) = stem.text("observed") {
        let expires = stem
            .text("expires")
            .map_or_default(|expires| format!(" and `expires` {expires}"));
        say(out, &format!("`observed` is now {observed}{expires}"))?;
    }
    if let Some(today) = assessed {
        say(
            out,
            &format!("`assessed` is now {today}: the same evidence supports the same confidence"),
        )?;
    }
    if !confirmed {
        // The check passes once the confidence is judged, whatever the body says.
        say(
            out,
            &format!(
                "Check that the claim in the body of {} still holds with this evidence, and correct it if it does not.",
                record_rel_path(id)
            ),
        )?;
    }
    Ok(())
}

/// Rechecks one stem of a record against what is true now: a `command` stem against the
/// output on `input`, a `source` stem against its file or the `lines` to quote again.
/// Evidence that still holds gets today's date, and so does `assessed` when the record has
/// it and its judgment covers the stems, since the same evidence supports the same
/// judgment.
///
/// Returns whether the record now matches what was found.
pub(crate) fn refresh(
    store: &Store,
    request: &Refresh,
    today: Date,
    input: Input,
    out: &mut dyn Write,
) -> Result<bool, Error> {
    let Refresh {
        id,
        number,
        lines,
        accept,
    } = *request;
    // The stem is looked up once without the lock, to learn whether output has to be
    // read. The command that prints it can run for a long time, and other writers must
    // not wait for it.
    let (_, first) = load(store, id)?;
    let number = pick(&first.record, number)?;
    let is_command = first.record.stems[number - 1].provenance == Some(Provenance::Command);
    if is_command && lines.is_some() {
        return Err(invalid(
            "`lines=` quotes a file and is for a `source` stem".to_owned(),
        ));
    }
    let output = if is_command {
        Some(input()?.ok_or_else(|| {
            invalid(format!(
                "standard input had no output to compare with the stem: run the stem's command and pipe its output in, as in `<command> | epistem stem refresh {id} {number}`. A command that prints only on standard error needs `2>&1`. If it prints nothing now, the stem has no evidence left: correct the record. epistem does not run the command"
            ))
        })?)
    } else {
        None
    };

    let _lock = store.lock()?;
    let (text, before) = load(store, id)?;
    let record = &before.record;
    let number = pick(record, Some(number))?;
    let stem = &record.stems[number - 1];
    let label = stem.label(number - 1);
    let found = match (stem.provenance, output) {
        (Some(Provenance::Command), Some(output)) => {
            recheck_command(stem, &label, &output, accept, out)?
        }
        (Some(Provenance::Source), None) => {
            recheck_source(store, stem, &label, lines, accept, out)?
        }
        // Another writer changed the stem between the two reads.
        _ => {
            return Err(invalid(format!(
                "{label} changed while the command ran: run it again"
            )));
        }
    };
    let Some(Found {
        mut fields,
        confirmed,
    }) = found
    else {
        return Ok(false);
    };

    fields.extend(redate(stem, today));
    // The same evidence supports the same judgment, when the judgment was of these stems.
    // After another stem changed, the writer has to judge again, and a new date would
    // hide that.
    let reassessed = confirmed && record.assessed.is_some() && judgment_covers(store, id, record)?;
    let mut changes: Vec<Change> = fields
        .iter()
        .map(|(name, text)| Change::stem_text(number, name, text))
        .collect();
    if reassessed {
        changes.push(Change::record_text(
            "assessed",
            &today.to_string(),
            "confidence",
        ));
    }
    if changes.is_empty() {
        return Ok(true);
    }
    let path = record_rel_path(id);
    // Asked before the write, so that a command that fails has written nothing.
    let committed = !confirmed && record.confidence.is_some() && is_committed(store, id)?;
    // New output can hold a secret or take the record over its size limit.
    let parsed = save(
        store,
        id,
        &text,
        &changes,
        |edited| {
            edited.stems.len() == record.stems.len()
                && (!reassessed || edited.assessed == Some(today))
                && edited.stems.get(number - 1).is_some_and(|stem| {
                    fields
                        .iter()
                        .all(|(name, text)| stem.text(name) == Some(text.as_str()))
                })
        },
        today,
        &format!("{label} of {path} was not changed"),
    )?;

    let refreshed = &parsed.record.stems[number - 1];
    say_what_changed(out, id, refreshed, reassessed.then_some(today), confirmed)?;
    if !confirmed
        && record.confidence.is_some()
        && asks_for_judgment(&parsed.record, refreshed, committed)
    {
        say(out, &judge_again(id))?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first stem of a record whose front matter has `stem` in it.
    fn stem(stem: &str) -> Stem {
        let text = format!(
            "+++\nid = \"r\"\ntopic = \"t\"\nconfidence = \"low\"\nrecheck = \"c\"\n\n[[stem]]\n{stem}+++\n\nA claim.\n"
        );
        record::parse(&text, "r").unwrap().record.stems.remove(0)
    }

    #[test]
    fn a_recheck_moves_the_dates_forward_and_never_back() {
        let today = Date::constant(2026, 11, 14);
        let dated = |fields: &str| redate(&stem(fields), today);
        let command = "provenance = \"command\"\nrun = \"c\"\noutput = \"o\"\n";
        // The period of 30 days is kept.
        assert_eq!(
            dated(&format!(
                "{command}observed = \"2026-10-01\"\nexpires = \"2026-10-31\"\n"
            )),
            [
                ("observed", "2026-11-14".to_owned()),
                ("expires", "2026-12-14".to_owned())
            ]
        );
        // A date that the calendar cannot move further stays.
        assert_eq!(
            dated(&format!(
                "{command}observed = \"2026-10-01\"\nexpires = \"9999-12-31\"\n"
            )),
            [
                ("observed", "2026-11-14".to_owned()),
                ("expires", "9999-12-31".to_owned())
            ]
        );
        // A stem with `expires` alone gets the default period, and keeps a later date.
        let source = "provenance = \"source\"\npath = \"a.rs\"\nquote = \"q\"\n";
        assert_eq!(
            dated(&format!("{source}expires = \"2026-11-01\"\n")),
            [("expires", "2026-12-14".to_owned())]
        );
        assert_eq!(
            dated(&format!("{source}expires = \"2030-01-01\"\n")),
            [("expires", "2030-01-01".to_owned())]
        );
        assert_eq!(dated(source), []);
    }

    #[test]
    fn a_link_is_replaced_by_its_label() {
        assert_eq!(
            without_links("| [U4](parts/u4.md) | 3.3 V regulator |"),
            "| U4 | 3.3 V regulator |"
        );
        assert_eq!(
            without_links("see [the `run` field](design.md#stems) and [hooks](hooks.md)."),
            "see the `run` field and hooks."
        );
        // Brackets that are not a link stay as they are.
        for plain in [
            "values[3] = 1",
            "a [note] (see below)",
            "[label](unclosed",
            "- [ ] a task",
            "no brackets",
            "",
        ] {
            assert_eq!(without_links(plain), plain, "{plain}");
        }
    }

    #[test]
    fn only_a_difference_in_links_is_said_to_be_one() {
        let said = |old: &str, new: &str| {
            let mut out = Vec::new();
            say_if_only_links_differ(&mut out, "stem 1 (source)", old, new).unwrap();
            String::from_utf8(out).unwrap()
        };
        let note = "stem 1 (source): the two differ only in Markdown links\n";
        assert_eq!(
            said("| U4 | regulator |", "| [U4](u4.md) | regulator |"),
            note
        );
        // A link that is taken away, or that leads elsewhere, is still only a link.
        assert_eq!(said("see [hooks](hooks.md)", "see hooks"), note);
        assert_eq!(
            said("see [hooks](hooks.md)", "see [hooks](checks.md)"),
            note
        );
        assert_eq!(
            said("| U4 | regulator |", "| [U4](u4.md) | 5 V regulator |"),
            ""
        );
        assert_eq!(said("see [hooks](hooks.md)", "see [checks](hooks.md)"), "");
    }

    #[test]
    fn a_diff_marks_what_was_removed_and_added() {
        assert_eq!(
            diff("a\nb\nc\n", "a\nx\nc\nd\n"),
            ["  a", "- b", "+ x", "  c", "+ d"]
        );
        assert_eq!(diff("a\n", "a\n"), ["  a"]);
        assert_eq!(diff("", "a\n"), ["+ a"]);
        assert_eq!(diff("a\n", ""), ["- a"]);
    }
}
