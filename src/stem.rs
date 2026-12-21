//! `epistem stem add` and `epistem stem remove`: evidence without hand-written TOML.
//! `epistem stem refresh` is in [`refresh`] and `epistem stem set` in [`set`], and what
//! they share is here: loading and saving a record, and quoting what a stem cites.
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
use crate::finding::Finding;
use crate::git;
use crate::provenance::{DEFAULT_EXPIRY_DAYS, FieldKind, Provenance, field_kind};
use crate::record::{self, Parsed, Record, Stem, Value};
use crate::state::{self, Cited};
use crate::store::{RecordFile, Store, record_rel_path};

mod refresh;
mod set;

pub(crate) use refresh::{GIVEN, Refresh, refresh};
pub(crate) use set::set;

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

/// The errors that writing `edited` as the record `id` would give the store and that it
/// does not have now.
pub(crate) fn new_errors(
    store: &Store,
    id: &str,
    edited: &str,
    today: Date,
) -> Result<Vec<Finding>, Error> {
    let files = store.load()?;
    let mut ids: BTreeSet<&str> = files.iter().map(|file| file.file_id.as_str()).collect();
    ids.insert(id);
    let before = files.iter().find(|file| file.file_id == id);
    let after = RecordFile::from_bytes(id.to_owned(), edited.as_bytes());
    content::introduced(store.root(), &ids, before, &after, today)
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
    let errors = new_errors(store, id, edited, today)?;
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

/// Whether the judgment of `record` covers its stems as they are: the digest that
/// `epistem assess` wrote matches them, or, in a record without one, they are the stems
/// that `HEAD` holds. A record that no commit holds was given its confidence with its
/// stems.
pub(crate) fn judgment_covers(store: &Store, id: &str, record: &Record) -> Result<bool, Error> {
    if let Some(judged) = &record.judged {
        return Ok(*judged == state::evidence_digest(&record.stems));
    }
    let Some(text) = git::file_at(store.root(), "HEAD", &record_rel_path(id))? else {
        return Ok(true);
    };
    Ok(record::parse(&text, id)
        .is_ok_and(|head| state::evidence(&head.record.stems) == state::evidence(&record.stems)))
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
    let requires = |name: &str| provenance.required().any(|required| required == name);
    if requires("observed") && !fields.contains_key("observed") {
        fields.insert("observed".to_owned(), today.to_string());
    }
    if requires("expires") && !fields.contains_key("expires") {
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
    let first: Vec<&str> = provenance.written_first().collect();
    let in_order = first
        .into_iter()
        .chain(fields.keys().map(String::as_str))
        .filter(|name| fields.contains_key(*name));
    for name in in_order {
        if !ordered.iter().any(|(listed, _)| listed == name) {
            ordered.push((name.to_owned(), written(name, &fields[name])));
        }
    }
    ordered
}

/// The fields of `stem` in the order to write them, for a stem that is written into
/// another record as it is. Fails for a stem without a valid provenance.
pub(crate) fn as_written(stem: &Stem) -> Result<Vec<(String, Written)>, Error> {
    let provenance = stem.provenance.ok_or_else(|| {
        invalid("a stem has no valid `provenance`: fix what `epistem check` reports".to_owned())
    })?;
    let fields: BTreeMap<String, String> = stem
        .fields
        .iter()
        .map(|(name, value)| {
            let text = match value {
                Value::Text(text) => text.clone(),
                Value::Count(count) => count.to_string(),
            };
            (name.clone(), text)
        })
        .collect();
    Ok(in_writing_order(provenance, &fields))
}

/// `first, second, and third`.
pub(crate) fn listed(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [first, second] => format!("{first} and {second}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}

/// `path` as a stem holds it: `./src/a.rs`, as a shell completes it, is `src/a.rs`.
fn without_dot_prefix(path: &str) -> &str {
    let mut path = path;
    while let Some(rest) = path.strip_prefix("./") {
        path = rest.trim_start_matches('/');
    }
    path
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
    if let Some(path) = fields.get_mut("path") {
        *path = without_dot_prefix(path).to_owned();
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

/// Whether `epistem check` asks for the confidence of `record` to be judged again now
/// that its evidence changed: `stem` was added to it or holds other evidence. A digest in
/// `judged` no longer matches. Without one the stems are compared with the record at
/// `HEAD`, so a record that no commit holds yet is not asked about. A judgment dated
/// before the stem was observed is asked about in either case. `committed` is whether a
/// commit holds the record.
fn asks_for_judgment(record: &Record, stem: &Stem, committed: bool) -> bool {
    let observed = stem.date("observed");
    let outdated = record
        .assessed
        .zip(observed)
        .is_some_and(|(assessed, observed)| assessed < observed);
    outdated || record.judged.is_some() || committed
}

fn say(out: &mut dyn Write, line: &str) -> Result<(), Error> {
    writeln!(out, "{line}").map_err(Error::Output)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_read_as_prose() {
        let items = |count: usize| -> Vec<String> {
            ["a", "b", "c"][..count]
                .iter()
                .map(ToString::to_string)
                .collect()
        };
        assert_eq!(listed(&items(1)), "a");
        assert_eq!(listed(&items(2)), "a and b");
        assert_eq!(listed(&items(3)), "a, b, and c");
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
