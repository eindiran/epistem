//! `epistem stem add` and `epistem stem refresh`: evidence without hand-written TOML.
//!
//! epistem never runs a command that a record names. The output of a `command` stem is
//! read from standard input, so the writer runs the command, where an agent's harness
//! shows it and can refuse it. A tool that ran the `run` field of a record would run
//! whatever a record holds, under its own name.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;

use jiff::civil::Date;

use crate::annex;
use crate::content;
use crate::date;
use crate::edit::{self, Change, Written};
use crate::error::Error;
use crate::git;
use crate::provenance::{DEFAULT_EXPIRY_DAYS, FieldKind, Provenance, field_kind};
use crate::record::{self, Parsed, Record, Stem, Value};
use crate::spelling;
use crate::state::{self, Cited};
use crate::store::{RecordFile, Store, record_rel_path};

/// Reads everything on standard input once, when a command needs it. `None` when
/// nothing was piped in.
pub(crate) type Input<'a> = &'a mut dyn FnMut() -> Result<Option<String>, Error>;

fn invalid(message: String) -> Error {
    Error::Invalid(message)
}

pub(crate) fn load(store: &Store, id: &str) -> Result<(String, Parsed), Error> {
    let text = store.read(id)?;
    let parsed = record::parse(&text, id).map_err(|message| Error::Record {
        path: record_rel_path(id),
        message,
    })?;
    Ok((text, parsed))
}

/// Applies `changes` to the text of the record `id`. Fails when the result does not hold
/// what the caller meant to write, which `holds` says.
fn edited(
    id: &str,
    text: &str,
    changes: &[Change],
    holds: impl FnOnce(&Record) -> bool,
) -> Result<(String, Parsed), Error> {
    edit::apply(text, id, changes, holds).map_err(|message| Error::Record {
        path: record_rel_path(id),
        message,
    })
}

/// Applies `changes` to the record `id` and saves the result, as every command that
/// changes a record does. Nothing is written when the result does not pass `holds`, or
/// when it would give the store an error that it does not have now. `what` says what was
/// not done then.
pub(crate) fn save(
    store: &Store,
    id: &str,
    text: &str,
    changes: &[Change],
    holds: impl FnOnce(&Record) -> bool,
    today: Date,
    what: &str,
) -> Result<Parsed, Error> {
    let (edited, parsed) = edited(id, text, changes, holds)?;
    refuse_new_errors(store, id, &edited, today, what)?;
    store.write(id, &edited)?;
    Ok(parsed)
}

/// A range of lines in a file, counted from 1, both ends included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Lines {
    first: usize,
    last: usize,
}

impl Lines {
    /// Parses `<n>` or `<n>-<m>`.
    fn parse(text: &str) -> Option<Self> {
        let (first, last) = text.split_once('-').unwrap_or((text, text));
        let (first, last) = (first.parse().ok()?, last.parse().ok()?);
        (first >= 1 && first <= last).then_some(Self { first, last })
    }
}

fn bad_lines(text: &str) -> Error {
    invalid(format!(
        "`lines={text}` is not a line number or a range such as 12 or 12-18"
    ))
}

/// The bytes that a `source` stem cites: a file under the repository root, as it is or
/// as a commit has it, or a commit's message.
fn read_cited(store: &Store, cited: Cited) -> Result<Vec<u8>, Error> {
    let Cited::File(path) = cited else {
        return cited
            .read(store.root(), store.root())
            .map_err(|unreadable| invalid(unreadable.message));
    };
    if !record::stays_inside(path) {
        return Err(invalid(format!(
            "`path` is `{path}`, which is not a path relative to the repository root"
        )));
    }
    let full = store.root().join(path);
    if annex::is_link_without_content(&full) {
        return Err(invalid(state::no_content(path)));
    }
    let bytes = fs::read(&full).map_err(|source| Error::Read { path: full, source })?;
    if annex::is_pointer(&bytes) {
        return Err(invalid(state::no_content(path)));
    }
    Ok(bytes)
}

/// The digest that a `sha256` field holds for what `cited` names.
fn digest(store: &Store, cited: Cited) -> Result<String, Error> {
    let bytes = read_cited(store, cited)?;
    match cited {
        Cited::File(path) => state::file_digest(store.root(), path, &bytes),
        Cited::FileAt { .. } | Cited::Message(_) => Ok(state::sha256_hex(&bytes)),
    }
}

/// The text of `lines` in what `cited` names. One line is given without its indentation.
/// Several lines are kept as they are, so the quote reads like the file.
fn quote_lines(store: &Store, cited: Cited, lines: Lines) -> Result<String, Error> {
    let bytes = read_cited(store, cited)?;
    let text = String::from_utf8_lossy(&bytes);
    let all: Vec<&str> = text.lines().collect();
    if lines.last > all.len() {
        return Err(invalid(format!(
            "{} has {} lines, fewer than {}",
            cited.name(),
            all.len(),
            lines.last
        )));
    }
    let chosen = &all[lines.first - 1..lines.last];
    Ok(match chosen {
        [one] => one.trim().to_owned(),
        several => several.join("\n") + "\n",
    })
}

/// Splits `name=value` arguments. `lines=` is not a field and is returned apart.
fn parse_pairs(pairs: &[String]) -> Result<(BTreeMap<String, String>, Option<String>), Error> {
    let mut fields = BTreeMap::new();
    let mut lines = None;
    for pair in pairs {
        let Some((name, value)) = pair.split_once('=') else {
            return Err(invalid(format!(
                "`{pair}` is not a field: write it as name=value"
            )));
        };
        if name.is_empty() {
            return Err(invalid(format!(
                "`{pair}` has no field name: write it as name=value"
            )));
        }
        if name == "provenance" {
            return Err(invalid(
                "`provenance` is not a field: it is the argument before the fields".to_owned(),
            ));
        }
        let repeated = if name == "lines" {
            lines.replace(value.to_owned()).is_some()
        } else {
            fields.insert(name.to_owned(), value.to_owned()).is_some()
        };
        if repeated {
            return Err(invalid(format!("`{name}` is given twice")));
        }
    }
    Ok((fields, lines))
}

fn written(name: &str, value: &str) -> Written {
    match field_kind(name) {
        // A count is written bare, and as TOML spells the number: `03` is not one.
        // Anything else is left for the parser to reject.
        Some(FieldKind::Count) => value.parse::<i64>().map_or_else(
            |_| Written::Text(value.to_owned()),
            |count| Written::Bare(count.to_string()),
        ),
        _ => Written::Text(value.to_owned()),
    }
}

/// Fails when writing `edited` as the record `id` would give the store an error that
/// it does not have now. `what` says what was not done.
fn refuse_new_errors(
    store: &Store,
    id: &str,
    edited: &str,
    today: Date,
    what: &str,
) -> Result<(), Error> {
    let files = store.load()?;
    let mut ids: BTreeSet<&str> = files.iter().map(|file| file.file_id.as_str()).collect();
    ids.insert(id);
    let before = files.iter().find(|file| file.file_id == id);
    let after = RecordFile::from_bytes(id.to_owned(), edited.as_bytes());
    let errors = content::introduced(store.root(), &ids, before, &after, today)?;
    if errors.is_empty() {
        Ok(())
    } else {
        Err(content::refusal(what, &errors))
    }
}

/// Whether the stem field `name` holds `value` as it was given on the command line.
fn holds(stem: &Stem, name: &str, value: &str) -> bool {
    match stem.fields.get(name) {
        Some(Value::Text(text)) => text == value,
        Some(Value::Count(count)) => value.parse() == Ok(*count),
        None => false,
    }
}

/// What to tell the writer after the evidence of a record with a confidence changed.
pub(crate) fn judge_again(id: &str) -> String {
    format!(
        "Judge the confidence against the stems, then run `epistem assess {id}`, with `--confidence <level>` when the value changes."
    )
}

/// Replaces the `rev` of a new `source` stem with the full id of the commit it names. A
/// name such as `HEAD` comes to mean another commit, and the stem is to stay as written.
fn pin_commit(store: &Store, fields: &mut BTreeMap<String, String>) -> Result<(), Error> {
    let Some(rev) = fields.get("rev") else {
        return Ok(());
    };
    let id = git::commit_id(store.root(), rev)?.ok_or_else(|| {
        invalid(format!(
            "`rev={rev}` does not name a commit in this repository"
        ))
    })?;
    fields.insert("rev".to_owned(), id);
    Ok(())
}

/// A line for the writer when `quote` is in the file it was taken from more than once.
/// Such a stem still matches after the place it was taken from has changed.
fn repeated_quote(store: &Store, cited: Cited, quote: &str) -> Result<Option<String>, Error> {
    if !matches!(cited, Cited::File(_)) {
        return Ok(None);
    }
    let bytes = read_cited(store, cited)?;
    let text = String::from_utf8_lossy(&bytes);
    let count = state::occurrences(&text, quote, cited.comparison());
    Ok((count > 1).then(|| {
        format!(
            "The quote is in {} {count} times: quote more lines, so that the stem names one place.",
            cited.name()
        )
    }))
}

/// Fills in what the writer left to the command: the quote from `lines`, the digest for
/// `sha256=auto`, and the dates the provenance requires.
fn complete_fields(
    store: &Store,
    provenance: Provenance,
    fields: &mut BTreeMap<String, String>,
    lines: Option<&str>,
    today: Date,
) -> Result<(), Error> {
    let field = |name: &str| fields.get(name).map(String::as_str);
    let cited = Cited::new(field("rev"), field("path"));
    let mut computed = Vec::new();
    if let Some(lines) = lines {
        if provenance != Provenance::Source {
            return Err(invalid(
                "`lines=` quotes a file and is for a `source` stem".to_owned(),
            ));
        }
        if fields.contains_key("quote") {
            return Err(invalid(
                "`lines=` and `quote=` both give the quote: use one".to_owned(),
            ));
        }
        let cited = cited.ok_or_else(|| {
            invalid(
                "`lines=` needs `path=<file>`, or `rev=<commit>` to quote the commit's message"
                    .to_owned(),
            )
        })?;
        let range = Lines::parse(lines).ok_or_else(|| bad_lines(lines))?;
        computed.push(("quote", quote_lines(store, cited, range)?));
    }
    if field("sha256") == Some("auto") {
        let file = cited
            .filter(|cited| !matches!(cited, Cited::Message(_)))
            .ok_or_else(|| invalid("`sha256=auto` needs `path=<file>`".to_owned()))?;
        computed.push(("sha256", digest(store, file)?));
    }
    for (name, value) in computed {
        fields.insert(name.to_owned(), value);
    }
    let required = provenance.required();
    if required.contains(&"observed") && !fields.contains_key("observed") {
        fields.insert("observed".to_owned(), today.to_string());
    }
    if required.contains(&"expires") && !fields.contains_key("expires") {
        let from = fields
            .get("observed")
            .and_then(|observed| date::parse(observed))
            .unwrap_or(today);
        let expires = date::days_after(from, DEFAULT_EXPIRY_DAYS).unwrap_or(from);
        fields.insert("expires".to_owned(), expires.to_string());
    }
    Ok(())
}

/// The fields of a new stem in the order to write them: the provenance first, then the
/// fields that [`Provenance::written_first`] lists, then the rest by name.
fn in_writing_order(
    provenance: Provenance,
    fields: &BTreeMap<String, String>,
) -> Vec<(String, Written)> {
    let mut ordered: Vec<(String, Written)> = vec![(
        "provenance".to_owned(),
        Written::Text(provenance.name().to_owned()),
    )];
    let in_order = provenance
        .written_first()
        .iter()
        .copied()
        .chain(fields.keys().map(String::as_str))
        .filter(|name| fields.contains_key(*name));
    for name in in_order {
        if !ordered.iter().any(|(listed, _)| listed == name) {
            ordered.push((name.to_owned(), written(name, &fields[name])));
        }
    }
    ordered
}

/// Adds a stem of `provenance` to the record `id` from `name=value` arguments. For a
/// `command` stem without `output=`, the output is read from `input`.
///
/// Nothing is written when the stem would be invalid. The error lists every problem with
/// it, in the words `epistem check` uses.
pub(crate) fn add(
    store: &Store,
    id: &str,
    provenance: Provenance,
    pairs: &[String],
    today: Date,
    input: Input,
    out: &mut dyn Write,
) -> Result<(), Error> {
    let (mut fields, lines) = parse_pairs(pairs)?;
    // `./src/a.rs`, as a shell completes it, is the path `src/a.rs`.
    if let Some(path) = fields.get_mut("path") {
        while let Some(rest) = path.strip_prefix("./") {
            *path = rest.trim_start_matches('/').to_owned();
        }
    }
    // A record that is not there is reported before the output is waited for.
    store.read(id)?;
    // The output is read before the lock is taken. The command that prints it can run
    // for a long time, and other writers must not wait for it.
    if provenance == Provenance::Command && !fields.contains_key("output") {
        let output = input()?.ok_or_else(|| {
            invalid(
                "a `command` stem needs the command's output, and standard input had none: pipe it in, as in `<command> | epistem stem add ...`, or give `output=<text>`. A command that prints only on standard error needs `2>&1`. epistem does not run the command"
                    .to_owned(),
            )
        })?;
        fields.insert("output".to_owned(), output);
    }
    if provenance == Provenance::Command
        && let Some(output) = fields.get_mut("output")
    {
        *output = tidy(output);
    }

    let _lock = store.lock()?;
    let (text, before) = load(store, id)?;
    let path = record_rel_path(id);
    let not_added = format!("the stem was not added to {path}");

    // A file in the work tree has to be one that a commit can hold. A stem with `rev`
    // reads a file that a commit holds already.
    let pinned = provenance == Provenance::Source && fields.contains_key("rev");
    if pinned {
        pin_commit(store, &mut fields)?;
    } else if provenance == Provenance::Source
        && let Some(cited) = fields.get("path")
        && record::stays_inside(cited)
        && let Some(reason) = content::uncommittable_reason(store.root(), cited)?
    {
        // Refused before the file is read: it may be outside the repository.
        return Err(invalid(format!("{not_added}: {reason}")));
    }
    complete_fields(store, provenance, &mut fields, lines.as_deref(), today)?;
    let ordered = in_writing_order(provenance, &fields);

    let number = before.record.stems.len() + 1;
    let appended = |record: &Record| {
        record.stems.len() == number
            && record.stems.last().and_then(|stem| stem.provenance) == Some(provenance)
    };
    let (edited, parsed) = edited(id, &text, &[Change::AppendStem(ordered)], appended)?;
    // A missing or invalid field, a quote that is not in its file, a premise that does
    // not exist, a secret, a record over the size limit: none of it is written. The
    // findings name the field at fault, so they come before the test that the stem
    // reads back as given, which an unknown field also fails.
    refuse_new_errors(store, id, &edited, today, &not_added)?;
    let stem = &parsed.record.stems[number - 1];
    if !fields.iter().all(|(name, value)| holds(stem, name, value)) {
        return Err(Error::Record {
            path,
            message: "the stem did not read back as it was given: add it by hand".to_owned(),
        });
    }
    // What the lines after the write say is found out before it. A command that fails
    // has then written nothing.
    let untracked = match fields.get("path") {
        Some(cited) if provenance == Provenance::Source && !pinned => {
            git::tracked(store.root(), &[cited.as_str()])?.is_empty()
        }
        _ => false,
    };
    let repeated = match (stem.text("quote"), Cited::of(stem)) {
        (Some(quote), Some(cited)) => repeated_quote(store, cited, quote)?,
        _ => None,
    };
    let judge = before.record.confidence.is_some()
        && asks_for_judgment(&parsed.record, stem, is_committed(store, id)?);
    store.write(id, &edited)?;

    let label = record::stem_label(number, Some(provenance));
    writeln!(out, "added {label} to {path}").map_err(Error::Output)?;
    if untracked && let Some(cited) = fields.get("path") {
        writeln!(
            out,
            "`{cited}` is not tracked by git: run `git add {cited}` with the record, so that the commit holds the file the stem cites."
        )
        .map_err(Error::Output)?;
    }
    if let Some(note) = repeated {
        writeln!(out, "{note}").map_err(Error::Output)?;
    }
    if judge {
        writeln!(out, "{}", judge_again(id)).map_err(Error::Output)?;
    }
    Ok(())
}

/// Removes stem `number`, counted from 1, from the record `id`. The stems after it move
/// up by one. An artifact that only the removed stem cited stays in the store.
pub(crate) fn remove(
    store: &Store,
    id: &str,
    number: usize,
    today: Date,
    out: &mut dyn Write,
) -> Result<(), Error> {
    let _lock = store.lock()?;
    let (text, before) = load(store, id)?;
    let path = record_rel_path(id);
    let stems = &before.record.stems;
    let Some(index) = number.checked_sub(1).filter(|index| *index < stems.len()) else {
        return Err(invalid(format!(
            "{path} has no stem {number}: its stems are numbered from 1 to {}",
            stems.len()
        )));
    };
    let mut kept = stems.clone();
    let removed = kept.remove(index);
    let judge = before.record.confidence.is_some()
        && (before.record.judged.is_some() || is_committed(store, id)?);
    save(
        store,
        id,
        &text,
        &[Change::RemoveStem(number)],
        |record| record.stems == kept,
        today,
        &format!("the stem was not removed from {path}"),
    )?;

    say(
        out,
        &format!("removed {} from {path}", removed.label(index)),
    )?;
    if kept.is_empty() {
        say(
            out,
            "The record has no stems now, and is listed as a hypothesis.",
        )?;
    } else if index < kept.len() {
        say(
            out,
            &format!("The stems after it are now numbered from {number}."),
        )?;
    }
    if let Some(artifact) = removed.text("artifact") {
        say(
            out,
            &format!(
                "`{artifact}` stays in the store: `epistem check` reports it when no stem cites it."
            ),
        )?;
    }
    if judge {
        say(out, &judge_again(id))?;
    }
    Ok(())
}

/// Whether a commit holds the record `id`, so that `epistem check` compares its stems
/// with that commit's.
fn is_committed(store: &Store, id: &str) -> Result<bool, Error> {
    Ok(git::file_at(store.root(), "HEAD", &record_rel_path(id))?.is_some())
}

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

/// Whether `epistem check` asks for the confidence of `record` to be judged again now
/// that its evidence changed: `stem` was added to it or holds other evidence. A digest in
/// `judged` no longer matches. Without one the stems are compared with the record at
/// `HEAD`, so a record that no commit holds yet is not asked about. A judgment dated
/// before the stem was observed is asked about in either case. `committed` is whether a
/// commit holds the record.
fn asks_for_judgment(record: &Record, stem: &Stem, committed: bool) -> bool {
    let observed = stem.text("observed").and_then(date::parse);
    let outdated = record
        .assessed
        .zip(observed)
        .is_some_and(|(assessed, observed)| assessed < observed);
    outdated || record.judged.is_some() || committed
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

fn say(out: &mut dyn Write, line: &str) -> Result<(), Error> {
    writeln!(out, "{line}").map_err(Error::Output)
}

/// What rechecking a stem found: the fields to write into it, and whether its evidence
/// is the same as before.
struct Found {
    fields: Vec<(&'static str, String)>,
    confirmed: bool,
}

/// `output` as a stem holds it: without the whitespace at the end of each line, which
/// includes the carriage return of a Windows line ending. It cannot be seen, and a
/// commit hook that trims it would change the evidence after it was judged.
fn tidy(output: &str) -> String {
    let mut tidy = output
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n");
    if output.ends_with('\n') {
        tidy.push('\n');
    }
    tidy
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
    fn line_ranges_are_one_number_or_two() {
        assert_eq!(
            Lines::parse("12"),
            Some(Lines {
                first: 12,
                last: 12
            })
        );
        assert_eq!(
            Lines::parse("12-18"),
            Some(Lines {
                first: 12,
                last: 18
            })
        );
        for invalid in ["", "0", "0-3", "18-12", "a", "3-", "-3", "1-2-3", "1,2"] {
            assert_eq!(Lines::parse(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn pairs_split_at_the_first_equals_sign() {
        let pairs = ["run=make A=1".to_owned(), "lines=3-4".to_owned()];
        let (fields, lines) = parse_pairs(&pairs).unwrap();
        assert_eq!(fields.get("run").map(String::as_str), Some("make A=1"));
        assert_eq!(lines.as_deref(), Some("3-4"));
        assert_eq!(fields.len(), 1);

        let no_value = parse_pairs(&["run".to_owned()]).unwrap_err();
        assert!(no_value.to_string().contains("name=value"), "{no_value}");
        let twice = parse_pairs(&["run=a".to_owned(), "run=b".to_owned()]).unwrap_err();
        assert_eq!(twice.to_string(), "`run` is given twice");
        let no_name = parse_pairs(&["=x".to_owned()]).unwrap_err();
        assert_eq!(
            no_name.to_string(),
            "`=x` has no field name: write it as name=value"
        );
        let provenance = parse_pairs(&["provenance=source".to_owned()]).unwrap_err();
        assert!(
            provenance.to_string().contains("is not a field"),
            "{provenance}"
        );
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

    #[test]
    fn a_count_is_written_bare_and_text_is_quoted() {
        assert_eq!(written("samples", "3"), Written::Bare("3".to_owned()));
        // As TOML spells the number: `03` is not one there.
        assert_eq!(written("samples", "03"), Written::Bare("3".to_owned()));
        assert_eq!(written("samples", "+12"), Written::Bare("12".to_owned()));
        assert_eq!(
            written("samples", "three"),
            Written::Text("three".to_owned())
        );
        assert_eq!(written("run", "3"), Written::Text("3".to_owned()));
        assert_eq!(written("unknown", "x"), Written::Text("x".to_owned()));
    }

    #[test]
    fn output_is_held_without_the_whitespace_at_its_line_ends() {
        let cases = [
            ("batch: 100\n", "batch: 100\n"),
            ("batch: 100", "batch: 100"),
            ("batch: 100  \nwindow: 10\t\n", "batch: 100\nwindow: 10\n"),
            ("batch: 100\r\nwindow: 10\r\n", "batch: 100\nwindow: 10\n"),
            // Whitespace inside a line and at its start is part of the output.
            ("  batch:\t100\n", "  batch:\t100\n"),
            ("one\n   \n\ntwo \n", "one\n\n\ntwo\n"),
            ("", ""),
        ];
        for (output, held) in cases {
            assert_eq!(tidy(output), held, "{output:?}");
        }
    }

    /// The fields that `complete_fields` gives a stem of `provenance` made from `given`.
    fn completed(provenance: Provenance, given: &[(&str, &str)]) -> Vec<(String, String)> {
        // No file is read without `lines=` or `sha256=auto`.
        let store = Store::at(std::path::PathBuf::from("/no-repository"));
        let mut fields = given
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        let today = date::parse("2026-11-14").unwrap();
        complete_fields(&store, provenance, &mut fields, None, today).unwrap();
        fields.into_iter().collect()
    }

    #[test]
    fn a_new_stem_gets_the_dates_that_its_provenance_requires() {
        let pair = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        assert_eq!(
            completed(Provenance::Command, &[]),
            [
                pair("expires", "2026-12-14"),
                pair("observed", "2026-11-14")
            ]
        );
        // The evidence is as old as the day it was observed, whenever it is recorded.
        assert_eq!(
            completed(Provenance::Post, &[("observed", "2026-10-01")]),
            [
                pair("expires", "2026-10-31"),
                pair("observed", "2026-10-01")
            ]
        );
        assert_eq!(
            completed(Provenance::Message, &[("expires", "2027-01-01")]),
            [
                pair("expires", "2027-01-01"),
                pair("observed", "2026-11-14")
            ]
        );
        // A document and a measurement are dated and do not expire.
        for provenance in [Provenance::Document, Provenance::Measurement] {
            assert_eq!(
                completed(provenance, &[]),
                [pair("observed", "2026-11-14")],
                "{provenance}"
            );
        }
        for provenance in [Provenance::Source, Provenance::Record] {
            assert_eq!(completed(provenance, &[]), [], "{provenance}");
        }
    }

    #[test]
    fn fields_are_written_in_the_order_of_the_design_and_then_by_name() {
        let fields = [
            ("artifact", ".artifacts/r/sheet.pdf"),
            ("locator", "table 4"),
            ("observed", "2026-11-14"),
            ("quote", "1.9 uA"),
            ("revision", "1.8"),
            ("title", "Product specification"),
            ("url", "https://example.com/spec.pdf"),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .into();
        let names: Vec<String> = in_writing_order(Provenance::Document, &fields)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(
            names,
            [
                "provenance",
                "title",
                "revision",
                "locator",
                "quote",
                "observed",
                "artifact",
                "url"
            ]
        );
    }
}
