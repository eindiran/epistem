//! The state of a record, computed from its stems each time it is read. No status is
//! stored. The rules are under "State" in `documentation/design.md`.

use std::collections::BTreeMap;
use std::fmt;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::Path;

use jiff::civil::Date;
use sha2::{Digest, Sha256};

use crate::annex;
use crate::date;
use crate::error::Error;
use crate::git;
use crate::provenance::Provenance;
use crate::record::{JUDGED_LEN, Stem, Value};
use crate::store::RecordFile;

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum State {
    /// The record has an error in its format or in a stem field. `epistem check` says
    /// which.
    Invalid,
    /// The record is not grounded: it has no stems, or a `record` stem leads to a
    /// hypothesis or back to the record. A guess that has not been checked.
    Hypothesis,
    /// The record is grounded and none of its stems is stale.
    Supported,
    /// Some evidence is stale. Recheck the claim before relying on it.
    NeedsRecheck,
}

impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Invalid => "invalid",
            Self::Hypothesis => "hypothesis",
            Self::Supported => "supported",
            Self::NeedsRecheck => "needs-recheck",
        })
    }
}

/// One reason for a record's state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reason {
    /// What is wrong, such as `stem 1 (command): expired on 2026-11-10`.
    pub(crate) text: String,
    /// What to do about it, written to follow the text: a colon and an instruction, or
    /// nothing. `epistem check` and `epistem show` print it, and a listing of many
    /// records leaves it out.
    pub(crate) hint: String,
}

impl Reason {
    fn new(text: String) -> Self {
        Self {
            text,
            hint: String::new(),
        }
    }
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.text, self.hint)
    }
}

/// A record's state and the reasons for it. `Supported` has no reasons.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Assessment {
    pub(crate) state: State,
    pub(crate) reasons: Vec<Reason>,
}

/// Collapses runs of whitespace, so that reindenting a file does not break a quote of it.
pub(crate) fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How a quote is compared with the text it was taken from. Runs of whitespace count as
/// one space either way. The reasons are in `epistem/quote-comparison.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Comparison {
    /// The quote is whole lines of the text, with nothing else on its first and last
    /// line. Text added to a quoted line changes what the line says.
    Lines,
    /// The quote is whole words of the text, wherever the lines break. Prose is wrapped
    /// again without a change to what it says, and a quote of part of a line is allowed
    /// where the text cannot change.
    Words,
}

/// The files that hold prose, by the extension of `path`.
fn is_prose(path: &str) -> bool {
    Path::new(path).extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("md") || extension.eq_ignore_ascii_case("txt")
    })
}

fn is_word(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// Whether a break between two neighboring characters would be inside a word.
fn inside_a_word(left: Option<char>, right: Option<char>) -> bool {
    left.zip(right)
        .is_some_and(|(left, right)| is_word(left) && is_word(right))
}

/// How many times `quote` is in `text` under `comparison`.
pub(crate) fn occurrences(text: &str, quote: &str, comparison: Comparison) -> usize {
    match comparison {
        Comparison::Lines => {
            let lines = |text: &str| -> Vec<String> {
                text.lines()
                    .map(normalize)
                    .filter(|line| !line.is_empty())
                    .collect()
            };
            let (have, want) = (lines(text), lines(quote));
            if want.is_empty() {
                return 0;
            }
            have.windows(want.len())
                .filter(|window| *window == want)
                .count()
        }
        Comparison::Words => {
            let (have, want) = (normalize(text), normalize(quote));
            if want.is_empty() {
                return 0;
            }
            let mut count = 0;
            let mut from = 0;
            while let Some(found) = have[from..].find(&want) {
                let start = from + found;
                let end = start + want.len();
                let cut_before =
                    inside_a_word(have[..start].chars().next_back(), want.chars().next());
                let cut_after = inside_a_word(want.chars().next_back(), have[end..].chars().next());
                if !cut_before && !cut_after {
                    count += 1;
                }
                // The next match may overlap this one.
                from = start + have[start..].chars().next().map_or(1, char::len_utf8);
            }
            count
        }
    }
}

/// The SHA-256 digest of `bytes` as lowercase hexadecimal.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            // Writing to a String cannot fail.
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

/// The digest that a `sha256` field holds for the file at `path`, which is relative to
/// the root of the repository at `repo` and has `bytes` in this checkout.
///
/// A checkout can give a text file Windows line endings that git does not store
/// (`core.autocrlf`, an `eol` attribute). The digest is then of the bytes with Unix line
/// endings, so that it is the same in every checkout
/// (`epistem/sha256-line-endings.md`). For any other file it is of the bytes.
pub(crate) fn file_digest(repo: &Path, path: &str, bytes: &[u8]) -> Result<String, Error> {
    if !bytes.windows(2).any(|pair| pair == b"\r\n") {
        return Ok(sha256_hex(bytes));
    }
    let mut unix = Vec::with_capacity(bytes.len());
    for (index, byte) in bytes.iter().enumerate() {
        if *byte != b'\r' || bytes.get(index + 1) != Some(&b'\n') {
            unix.push(*byte);
        }
    }
    // git says what it would store by the id it gives the content.
    let stored = git::object_id(repo, Some(path), bytes)?;
    let converted = stored.is_some() && stored == git::object_id(repo, None, &unix)?;
    Ok(sha256_hex(if converted { &unix } else { bytes }))
}

/// `stems` as evidence, in a fixed order and without their dates. The order of the stems
/// is not evidence, and neither are the dates: a recheck that finds the same output or
/// the same quote moves `observed` and `expires` and confirms what the stem already said.
pub(crate) fn evidence(stems: &[Stem]) -> Vec<Stem> {
    let mut stems: Vec<Stem> = stems
        .iter()
        .map(|stem| {
            let mut stem = stem.clone();
            stem.fields.remove("observed");
            stem.fields.remove("expires");
            stem
        })
        .collect();
    stems.sort();
    stems
}

/// A digest of [`evidence`], as `epistem assess` records it in `judged`: the same for
/// two lists of stems when they hold the same evidence.
pub(crate) fn evidence_digest(stems: &[Stem]) -> String {
    let mut text = String::new();
    // Each piece is written with its length and each stem with its number of fields, so
    // that no two lists of stems give the same text.
    let mut piece = |part: &str| {
        // Writing to a String cannot fail.
        let _ = write!(text, "{}:{part}", part.len());
    };
    for stem in evidence(stems) {
        piece(&stem.fields.len().to_string());
        piece(stem.provenance.map_or("", Provenance::name));
        for (name, value) in &stem.fields {
            piece(name);
            match value {
                Value::Text(value) => piece(value),
                Value::Count(count) => piece(&count.to_string()),
            }
        }
    }
    let mut digest = sha256_hex(text.as_bytes());
    digest.truncate(JUDGED_LEN);
    digest
}

/// What a `source` stem cites. A stem with `rev` is pinned to that commit: what it cites
/// cannot change, so the stem cannot go stale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cited<'a> {
    /// The file at this path, as it is now.
    File(&'a str),
    /// The file at `path` as the commit `rev` has it.
    FileAt { rev: &'a str, path: &'a str },
    /// The message of this commit.
    Message(&'a str),
}

/// What a clone can lack of the things a stem cites.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Missing {
    /// The commit that the stem is pinned to, as in a shallow clone.
    Commit,
    /// The content of an annexed file, as in a clone that has not fetched it.
    Content,
}

/// Why what a stem cites could not be read, in the words of a finding.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Unreadable {
    /// What the clone lacks, when that is why. It says nothing about the stem.
    pub(crate) missing: Option<Missing>,
    pub(crate) message: String,
}

/// A stem that could not be compared with what it cites, because the clone lacks that.
/// The stem is not known to be wrong.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct NotCompared {
    pub(crate) missing: Missing,
    /// What is missing and how to get it, in the words of a finding.
    pub(crate) message: String,
}

/// What to say about the annexed file at `path` when the clone lacks its content.
pub(crate) fn no_content(path: &str) -> String {
    format!(
        "`{path}` is an annexed file whose content is not in this clone, so the stem cannot be compared with it: get it with `git annex get {path}`"
    )
}

impl<'a> Cited<'a> {
    /// What a stem with these `rev` and `path` fields cites. `None` with neither.
    pub(crate) fn new(rev: Option<&'a str>, path: Option<&'a str>) -> Option<Self> {
        match (rev, path) {
            (Some(rev), Some(path)) => Some(Self::FileAt { rev, path }),
            (Some(rev), None) => Some(Self::Message(rev)),
            (None, Some(path)) => Some(Self::File(path)),
            (None, None) => None,
        }
    }

    /// `None` for a stem that has neither a valid `path` nor a valid `rev`.
    pub(crate) fn of(stem: &'a Stem) -> Option<Self> {
        Self::new(stem.text("rev"), stem.text("path"))
    }

    pub(crate) fn rev(self) -> Option<&'a str> {
        match self {
            Self::File(_) => None,
            Self::FileAt { rev, .. } | Self::Message(rev) => Some(rev),
        }
    }

    /// How messages name what is cited.
    pub(crate) fn name(self) -> String {
        match self {
            Self::File(path) => format!("`{path}`"),
            Self::FileAt { rev, path } => format!("`{path}` at commit {}", short(rev)),
            Self::Message(rev) => format!("the message of commit {}", short(rev)),
        }
    }

    /// How a quote of what is cited is compared with it. A file that can change is
    /// quoted in whole lines, unless it holds prose. What a commit holds cannot change,
    /// so part of a line may be quoted from it.
    pub(crate) fn comparison(self) -> Comparison {
        match self {
            Self::File(path) if !is_prose(path) => Comparison::Lines,
            Self::File(_) | Self::FileAt { .. } | Self::Message(_) => Comparison::Words,
        }
    }

    /// The cited bytes. A path without a commit is read under `files`, which is the work
    /// tree or a copy of the index. Commits are read from the repository at `repo`.
    pub(crate) fn read(self, files: &Path, repo: &Path) -> Result<Vec<u8>, Unreadable> {
        let unreadable = |message: String| Unreadable {
            missing: None,
            message,
        };
        let cannot_ask =
            |err: Error| unreadable(format!("{} cannot be read: {}", self.name(), err.chain()));
        let no_commit = |rev| Unreadable {
            missing: Some(Missing::Commit),
            message: format!(
                "commit {} is not in this clone, so the stem cannot be compared with it: fetch the commit, or cite one that the repository keeps",
                short(rev)
            ),
        };
        match self {
            Self::File(path) => {
                let full = files.join(path);
                let without_content = || Unreadable {
                    missing: Some(Missing::Content),
                    message: no_content(path),
                };
                match fs::read(&full) {
                    Ok(bytes) if annex::is_pointer(&bytes) => Err(without_content()),
                    Ok(bytes) => Ok(bytes),
                    Err(_) if annex::is_link_without_content(&full) => Err(without_content()),
                    Err(err) if err.kind() == io::ErrorKind::NotFound => {
                        Err(unreadable(format!("`{path}` does not exist")))
                    }
                    Err(err) => Err(unreadable(format!("`{path}` cannot be read: {err}"))),
                }
            }
            Self::FileAt { rev, path } => match git::blob_at(repo, rev, path) {
                Ok(Some(bytes)) => Ok(bytes),
                Ok(None) if git::is_commit(repo, rev).map_err(cannot_ask)? => Err(unreadable(
                    format!("`{path}` is not a file in commit {}", short(rev)),
                )),
                Ok(None) => Err(no_commit(rev)),
                Err(err) => Err(cannot_ask(err)),
            },
            Self::Message(rev) => git::commit_message(repo, rev)
                .map_err(cannot_ask)?
                .ok_or_else(|| no_commit(rev)),
        }
    }
}

/// The start of a commit id, long enough to name the commit in a message.
fn short(rev: &str) -> &str {
    rev.get(..10).unwrap_or(rev)
}

/// The ways a `source` stem no longer matches what it cites. Empty when it matches, and
/// for a stem that has neither a valid `path` nor a valid `rev`. `files` and `repo` are
/// where [`Cited::read`] reads.
///
/// Fails, with the reason, when the clone lacks the commit that the stem is pinned to or
/// the content of the annexed file that it cites. Nothing can be compared then, and the
/// stem is not known to be wrong.
pub(crate) fn source_drift(
    files: &Path,
    repo: &Path,
    stem: &Stem,
) -> Result<Vec<String>, NotCompared> {
    let Some(cited) = Cited::of(stem) else {
        return Ok(Vec::new());
    };
    let bytes = match cited.read(files, repo) {
        Ok(bytes) => bytes,
        Err(Unreadable {
            missing: Some(missing),
            message,
        }) => return Err(NotCompared { missing, message }),
        Err(unreadable) => return Ok(vec![unreadable.message]),
    };
    let name = cited.name();
    let read = String::from_utf8_lossy(&bytes);
    let text = normalize(&read);
    let mut drift = Vec::new();
    if let Some(quote) = stem.text("quote")
        && occurrences(&read, quote, cited.comparison()) == 0
    {
        // Still there as words, so a quoted line has gained or lost text.
        drift.push(if occurrences(&read, quote, Comparison::Words) == 0 {
            format!("the quote is not in {name}")
        } else {
            format!("the quote is not whole lines of {name}")
        });
    }
    if let Some(absent) = stem.text("absent")
        && text.contains(&normalize(absent))
    {
        drift.push(format!("the `absent` text is in {name}"));
    }
    if let Some(recorded) = stem.text("sha256") {
        let mut actual = sha256_hex(&bytes);
        // The digest may have been taken where the file has other line endings.
        if !actual.eq_ignore_ascii_case(recorded)
            && let Cited::File(path) = cited
            && let Ok(stored) = file_digest(repo, path, &bytes)
        {
            actual = stored;
        }
        if !actual.eq_ignore_ascii_case(recorded) {
            // A file at a commit never had another digest, so "now" would mislead.
            let now = if cited.rev().is_some() { "" } else { " now" };
            drift.push(format!("the SHA-256 of {name} is{now} {actual}"));
        }
    }
    Ok(drift)
}

/// The stem's `expires` date when it is before `today`. A stem is valid through its
/// expiry date.
fn expired(stem: &Stem, today: Date) -> Option<&str> {
    let expires = stem.text("expires")?;
    (date::parse(expires)? < today).then_some(expires)
}

/// The reason that stem `number` of the record `id` is stale by its date, when it is
/// past `expires`.
pub(crate) fn expiry_reason(id: &str, number: usize, stem: &Stem, today: Date) -> Option<Reason> {
    let expires = expired(stem, today)?;
    Some(Reason {
        text: format!("{}: expired on {expires}", stem.label(number - 1)),
        hint: refresh_hint(id, number, stem),
    })
}

/// The reasons that the `source` stem `number` of the record `id` is stale: each way in
/// which it no longer matches what it cites. `files` and `repo` are where
/// [`Cited::read`] reads.
pub(crate) fn drift_reasons(
    files: &Path,
    repo: &Path,
    id: &str,
    number: usize,
    stem: &Stem,
) -> Result<Vec<Reason>, NotCompared> {
    let drift = source_drift(files, repo, stem)?;
    if drift.is_empty() {
        return Ok(Vec::new());
    }
    let label = stem.label(number - 1);
    let hint = drift_hint(files, id, number, stem);
    Ok(drift
        .into_iter()
        .map(|drift| Reason {
            text: format!("{label}: {drift}"),
            hint: hint.clone(),
        })
        .collect())
}

pub(crate) fn holds_only_a_digest(stem: &Stem) -> bool {
    stem.text("quote").is_none() && stem.text("sha256").is_some()
}

/// What to do about stem `number` of the record `id` when it no longer matches what it
/// cites, for the end of a line about it. `files` is where the cited file is read.
///
/// A file that is not there cannot be quoted again, so the stem is pointed at the file
/// where it is now.
fn drift_hint(files: &Path, id: &str, number: usize, stem: &Stem) -> String {
    let gone = matches!(Cited::of(stem), Some(Cited::File(path))
        if fs::symlink_metadata(files.join(path)).is_err());
    if gone && (stem.text("quote").is_some() || stem.text("sha256").is_some()) {
        format!(
            ": if the file moved, cite it where it is now with `epistem stem refresh {id} {number} path=<file>`"
        )
    } else {
        refresh_hint(id, number, stem)
    }
}

/// How to recheck stem `number` of the record `id` with a command, for the end of a line
/// about it. Empty for a `record` stem, which follows its premise.
fn refresh_hint(id: &str, number: usize, stem: &Stem) -> String {
    match stem.provenance {
        Some(Provenance::Command) => format!(
            ": run the command again and pipe its output to `epistem stem refresh {id} {number}`"
        ),
        // A digest is taken again from the file. Lines of a file that may not be text
        // are not to be quoted.
        Some(Provenance::Source) if holds_only_a_digest(stem) => {
            format!(": record the new digest with `epistem stem refresh {id} {number} --accept`")
        }
        // No command can make a text absent again. The claim rests on its absence.
        Some(Provenance::Source) if stem.text("quote").is_none() => {
            ": read the claim again and correct the record".to_owned()
        }
        Some(Provenance::Source) => {
            let cited = match Cited::of(stem) {
                Some(Cited::Message(_)) => "the message",
                _ => "the file",
            };
            format!(": quote {cited} again with `epistem stem refresh {id} {number} lines=<n>-<m>`")
        }
        // Only the writer can read these again. One that reports a past event cannot
        // change, and takes a later date in place of a recheck.
        Some(Provenance::Message | Provenance::Post | Provenance::Document) => {
            let name = if stem.text("quote").is_none() && stem.text("reading").is_some() {
                "reading"
            } else {
                "quote"
            };
            format!(
                ": read it again and give what it says now to `epistem stem refresh {id} {number} {name}=<text>`, or give a report of a past event a later date with `epistem stem set {id} {number} expires=<date>`"
            )
        }
        Some(Provenance::Measurement) => format!(
            ": measure again and give the result to `epistem stem refresh {id} {number} value=<value>`"
        ),
        Some(Provenance::Record) | None => String::new(),
    }
}

/// The record a `record` stem is inferred from.
pub(crate) fn premise(stem: &Stem) -> Option<&str> {
    if stem.provenance == Some(Provenance::Record) {
        stem.text("id")
    } else {
        None
    }
}

/// Assesses every record in `files`, in the same order. `root` is the repository root,
/// which `source` stems cite paths from. `errors` has, for each file, what makes its
/// record invalid and does not show in the file alone. It can be shorter than `files`.
pub(crate) fn assess(
    root: &Path,
    files: &[RecordFile],
    errors: &[Vec<String>],
    today: Date,
) -> Vec<Assessment> {
    let mut assessments: Vec<Assessment> = files
        .iter()
        .enumerate()
        .map(|(index, file)| {
            let errors = errors.get(index).map_or(&[][..], Vec::as_slice);
            assess_alone(root, file, errors, today)
        })
        .collect();
    let position: BTreeMap<&str, usize> = files
        .iter()
        .enumerate()
        .map(|(index, file)| (file.file_id.as_str(), index))
        .collect();
    // For each record, its `record` stems: the stem's label, the id it names, and where
    // that record is in `files` when it exists.
    let premises: Vec<Vec<(String, &str, Option<usize>)>> = files
        .iter()
        .map(|file| {
            file.stems()
                .iter()
                .enumerate()
                .filter_map(|(index, stem)| {
                    let id = premise(stem)?;
                    Some((stem.label(index), id, position.get(id).copied()))
                })
                .collect()
        })
        .collect();

    // A stale premise makes its conclusions stale, and theirs in turn. Each pass can only
    // move records from supported to needs-recheck, so the loop ends.
    loop {
        let unusable = |premise: Option<usize>| {
            premise.is_none_or(|premise| {
                matches!(
                    assessments[premise].state,
                    State::NeedsRecheck | State::Invalid
                )
            })
        };
        let stale: Vec<usize> = (0..files.len())
            .filter(|index| {
                assessments[*index].state == State::Supported
                    && premises[*index]
                        .iter()
                        .any(|(_, _, premise)| unusable(*premise))
            })
            .collect();
        if stale.is_empty() {
            break;
        }
        for index in stale {
            assessments[index].state = State::NeedsRecheck;
        }
    }

    let grounded = grounded(&assessments, &premises);
    for (index, record_premises) in premises.iter().enumerate() {
        match assessments[index].state {
            State::NeedsRecheck => {
                for (label, id, premise) in record_premises {
                    let reason = match premise.map(|premise| assessments[premise].state) {
                        None => format!("{label}: record `{id}` does not exist"),
                        Some(State::NeedsRecheck) => {
                            format!("{label}: record `{id}` needs a recheck")
                        }
                        Some(State::Invalid) => format!("{label}: record `{id}` is invalid"),
                        Some(State::Hypothesis | State::Supported) => continue,
                    };
                    assessments[index].reasons.push(Reason::new(reason));
                }
            }
            // The record has stems and none is stale, yet it does not rest on evidence.
            // Every premise exists here, or the record would need a recheck.
            State::Supported if !grounded[index] => {
                assessments[index].state = State::Hypothesis;
                for (label, id, premise) in record_premises {
                    let Some(premise) = *premise else { continue };
                    if grounded[premise] {
                        continue;
                    }
                    let reason = if premise == index {
                        format!("{label}: the record cites itself")
                    } else if leads_to(premise, index, &premises) {
                        format!(
                            "{label}: record `{id}` cites this record in turn, so neither rests on evidence"
                        )
                    } else {
                        format!("{label}: record `{id}` is a hypothesis")
                    };
                    assessments[index].reasons.push(Reason::new(reason));
                }
            }
            State::Invalid | State::Hypothesis | State::Supported => {}
        }
    }
    assessments
}

/// Which records are grounded: a well-formed record with at least one stem whose `record`
/// stems all name grounded records.
///
/// This is the least fixed point of that rule. It starts with no record grounded and adds
/// records until none can be added, so records that cite only each other, or themselves,
/// are never grounded.
fn grounded(
    assessments: &[Assessment],
    premises: &[Vec<(String, &str, Option<usize>)>],
) -> Vec<bool> {
    let mut grounded = vec![false; assessments.len()];
    loop {
        let added: Vec<usize> = (0..assessments.len())
            .filter(|index| {
                // After `assess_alone`, a well-formed record with no stems is the only
                // kind in the hypothesis state.
                !grounded[*index]
                    && !matches!(
                        assessments[*index].state,
                        State::Invalid | State::Hypothesis
                    )
                    && premises[*index]
                        .iter()
                        .all(|(_, _, premise)| premise.is_some_and(|premise| grounded[premise]))
            })
            .collect();
        if added.is_empty() {
            return grounded;
        }
        for index in added {
            grounded[index] = true;
        }
    }
}

/// Whether following `record` stems from the record at `from` reaches the one at `target`.
fn leads_to(from: usize, target: usize, premises: &[Vec<(String, &str, Option<usize>)>]) -> bool {
    let mut seen = vec![false; premises.len()];
    let mut pending = vec![from];
    while let Some(index) = pending.pop() {
        if index == target {
            return true;
        }
        if !std::mem::replace(&mut seen[index], true) {
            pending.extend(
                premises[index]
                    .iter()
                    .filter_map(|(_, _, premise)| *premise),
            );
        }
    }
    false
}

/// A record's state from its own stems, before premises are followed.
fn assess_alone(root: &Path, file: &RecordFile, errors: &[String], today: Date) -> Assessment {
    let parsed = match &file.parsed {
        Ok(parsed) => parsed,
        Err(message) => {
            return Assessment {
                state: State::Invalid,
                reasons: vec![Reason::new(message.clone())],
            };
        }
    };
    if !parsed.issues.is_empty() || !errors.is_empty() {
        let reasons = parsed
            .issues
            .iter()
            .map(|issue| issue.message.clone())
            .chain(errors.iter().cloned())
            .map(Reason::new)
            .collect();
        return Assessment {
            state: State::Invalid,
            reasons,
        };
    }
    let stems = &parsed.record.stems;
    if stems.is_empty() {
        let reason = Reason::new("no stems: a hypothesis that has not been checked".to_owned());
        return Assessment {
            state: State::Hypothesis,
            reasons: vec![reason],
        };
    }
    // The reasons `epistem check` gives, so that `epistem show` also says what to do
    // about a stale stem.
    let mut reasons = Vec::new();
    for (index, stem) in stems.iter().enumerate() {
        let number = index + 1;
        if stem.provenance == Some(Provenance::Source) {
            match drift_reasons(root, root, &file.file_id, number, stem) {
                Ok(drift) => reasons.extend(drift),
                Err(not_compared) => reasons.push(Reason::new(format!(
                    "{}: {}",
                    stem.label(index),
                    not_compared.message
                ))),
            }
        }
        reasons.extend(expiry_reason(&file.file_id, number, stem, today));
    }
    let state = if reasons.is_empty() {
        State::Supported
    } else {
        State::NeedsRecheck
    };
    Assessment { state, reasons }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A reason is compared with the line that `epistem show` prints for it.
    impl PartialEq<&str> for Reason {
        fn eq(&self, other: &&str) -> bool {
            other.strip_prefix(self.text.as_str()) == Some(self.hint.as_str())
        }
    }

    impl PartialEq<String> for Reason {
        fn eq(&self, other: &String) -> bool {
            *self == other.as_str()
        }
    }

    const TODAY: Date = Date::constant(2026, 11, 14);

    fn record(id: &str, stems: &str) -> RecordFile {
        let text = format!(
            "+++\nid = \"{id}\"\ntopic = \"t\"\nconfidence = \"low\"\nrecheck = \"c\"\n{stems}+++\n\nA claim.\n"
        );
        RecordFile::from_bytes(id.to_owned(), text.as_bytes())
    }

    fn source_stem(path: &str, quote: &str) -> String {
        format!("[[stem]]\nprovenance = \"source\"\npath = \"{path}\"\nquote = '''{quote}'''\n")
    }

    fn premise_stem(id: &str) -> String {
        format!("[[stem]]\nprovenance = \"record\"\nid = \"{id}\"\n")
    }

    fn states(root: &Path, files: &[RecordFile]) -> Vec<State> {
        assess(root, files, &[], TODAY)
            .into_iter()
            .map(|assessment| assessment.state)
            .collect()
    }

    #[test]
    fn a_quote_of_code_is_whole_lines_of_it() {
        // The text, the quote, and how many times the quote is in the text.
        let cases = [
            ("MAX_BATCH = 50\n", "MAX_BATCH = 50", 1),
            // Indentation, runs of blanks, and the line ending are not part of a line.
            ("\t  MAX_BATCH  =  50  \r\n", "MAX_BATCH = 50", 1),
            ("limits = {\n    MAX_BATCH = 50\n}\n", "MAX_BATCH = 50", 1),
            // A value that grew, a name that grew, and text added to the line.
            ("MAX_BATCH = 500\n", "MAX_BATCH = 50", 0),
            ("OLD_MAX_BATCH = 50\n", "MAX_BATCH = 50", 0),
            ("MAX_BATCH = 50 if FAST else 5\n", "MAX_BATCH = 50", 0),
            // Between two quoted lines an empty line is no change, and another line is.
            ("a = 1\n\nb = 2\n", "a = 1\nb = 2\n", 1),
            ("a = 1\nc = 3\nb = 2\n", "a = 1\nb = 2\n", 0),
            // The same line in two places.
            ("retries: 3\n[upload]\nretries: 3\n", "retries: 3", 2),
            ("aa\naa\naa\n", "aa\naa\n", 2),
        ];
        for (text, quote, expected) in cases {
            assert_eq!(
                occurrences(text, quote, Comparison::Lines),
                expected,
                "{quote:?} in {text:?}"
            );
        }
    }

    #[test]
    fn a_quote_of_prose_is_whole_words_of_it() {
        let cases = [
            // The lines of prose break anywhere.
            ("The limit is 50 jobs\nper batch.\n", "50 jobs per batch", 1),
            ("The limit is 50\njobs.\n", "The limit is 50 jobs.", 1),
            // A match must not start or end inside a word or a number.
            ("The limit is 500 jobs.\n", "limit is 50", 0),
            ("The unlimited mode.\n", "limited mode", 0),
            ("A limit (the limit).\n", "limit", 2),
            ("Un café, deux cafés.\n", "café", 1),
            ("aa aa aa\n", "aa aa", 2),
        ];
        for (text, quote, expected) in cases {
            assert_eq!(
                occurrences(text, quote, Comparison::Words),
                expected,
                "{quote:?} in {text:?}"
            );
        }
    }

    #[test]
    fn what_is_cited_decides_how_its_quote_is_compared() {
        for code in ["src/limits.py", "Makefile", "docs/page.html", ".md/notes"] {
            assert_eq!(Cited::File(code).comparison(), Comparison::Lines, "{code}");
        }
        for prose in ["README.md", "notes/list.TXT"] {
            assert_eq!(
                Cited::File(prose).comparison(),
                Comparison::Words,
                "{prose}"
            );
        }
        // Part of a line can be quoted from a commit, which cannot change.
        let pinned = Cited::FileAt {
            rev: "0123abc",
            path: "src/limits.py",
        };
        assert_eq!(pinned.comparison(), Comparison::Words);
        assert_eq!(Cited::Message("0123abc").comparison(), Comparison::Words);
    }

    #[test]
    fn a_line_that_gained_text_is_told_apart_from_a_quote_that_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("src")).unwrap();
        let file = record("r", &source_stem("src/limits.py", "MAX_BATCH = 50"));
        let stem = &file.stems()[0];
        let drift = |code: &str| {
            fs::write(dir.path().join("src/limits.py"), code).unwrap();
            source_drift(dir.path(), dir.path(), stem).unwrap()
        };
        assert_eq!(drift("MAX_BATCH = 50\n"), Vec::<String>::new());
        assert_eq!(
            drift("MAX_BATCH = 50 if FAST else 5\n"),
            ["the quote is not whole lines of `src/limits.py`"]
        );
        assert_eq!(
            drift("MAX_BATCH = 500\n"),
            ["the quote is not in `src/limits.py`"]
        );
    }

    #[test]
    fn a_quote_survives_reindenting_and_fails_when_the_code_changes() {
        let dir = tempfile::tempdir().unwrap();
        let quote = "if retries > 3 {\n    return Err(Timeout);\n}";
        let files = [record("r", &source_stem("src/net.rs", quote))];

        fs::create_dir(dir.path().join("src")).unwrap();
        let code = dir.path().join("src/net.rs");
        fs::write(
            &code,
            "fn send() {\n        if retries > 3 {\n\t\treturn Err(Timeout);\n        }\n}\n",
        )
        .unwrap();
        assert_eq!(states(dir.path(), &files), [State::Supported]);

        fs::write(
            &code,
            "fn send() {\n    if retries > 5 {\n        return Err(Timeout);\n    }\n}\n",
        )
        .unwrap();
        let assessed = assess(dir.path(), &files, &[], TODAY);
        assert_eq!(assessed[0].state, State::NeedsRecheck);
        assert_eq!(
            assessed[0].reasons,
            [
                "stem 1 (source): the quote is not in `src/net.rs`: quote the file again with `epistem stem refresh r 1 lines=<n>-<m>`"
            ]
        );

        fs::remove_file(&code).unwrap();
        let assessed = assess(dir.path(), &files, &[], TODAY);
        assert_eq!(
            assessed[0].reasons,
            [
                "stem 1 (source): `src/net.rs` does not exist: if the file moved, cite it where it is now with `epistem stem refresh r 1 path=<file>`"
            ]
        );
    }

    #[test]
    fn a_hash_matches_the_file_bytes_in_either_case() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("part.step"), b"abc").unwrap();
        // SHA-256 of "abc", from FIPS 180-2 appendix B.1.
        let digest = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let stem = |digest: &str| {
            format!(
                "[[stem]]\nprovenance = \"source\"\npath = \"part.step\"\nsha256 = \"{digest}\"\n"
            )
        };
        let matching = [
            record("r", &stem(digest)),
            record("s", &stem(&digest.to_uppercase())),
        ];
        assert_eq!(
            states(dir.path(), &matching),
            [State::Supported, State::Supported]
        );

        fs::write(dir.path().join("part.step"), b"abd").unwrap();
        let assessed = assess(dir.path(), &matching[..1], &[], TODAY);
        assert_eq!(assessed[0].state, State::NeedsRecheck);
        assert!(
            assessed[0].reasons[0]
                .text
                .starts_with("stem 1 (source): the SHA-256 of `part.step` is now ")
        );
    }

    #[test]
    fn the_digest_follows_the_evidence_and_not_the_order_or_the_dates() {
        let stems = |text: &str| record("r", text).stems().to_vec();
        let command = |output: &str, observed: &str| {
            format!(
                "[[stem]]\nprovenance = \"command\"\nrun = \"x\"\noutput = \"{output}\"\nobserved = \"{observed}\"\nexpires = \"2026-12-31\"\n"
            )
        };
        let quote = source_stem("a.rs", "x");
        let digest = evidence_digest(&stems(&format!("{}{quote}", command("50", "2026-11-01"))));
        assert_eq!(digest.len(), 16);
        assert!(
            digest.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "{digest}"
        );

        let reordered = format!("{quote}{}", command("50", "2026-11-01"));
        assert_eq!(evidence_digest(&stems(&reordered)), digest);
        let rechecked = format!("{}{quote}", command("50", "2026-11-14"));
        assert_eq!(evidence_digest(&stems(&rechecked)), digest);

        for other in [
            format!("{}{quote}", command("80", "2026-11-01")),
            command("50", "2026-11-01"),
            format!(
                "{}{}",
                command("50", "2026-11-01"),
                source_stem("a.rs", "y")
            ),
            format!(
                "{}{}",
                command("50", "2026-11-01"),
                source_stem("b.rs", "x")
            ),
            String::new(),
        ] {
            assert_ne!(evidence_digest(&stems(&other)), digest, "{other}");
        }
        // Where one field ends and the next starts is part of the evidence.
        let run_and_output = |run: &str, output: &str| {
            command(output, "2026-11-01").replace("run = \"x\"", &format!("run = \"{run}\""))
        };
        assert_ne!(
            evidence_digest(&stems(&run_and_output("ab", "c"))),
            evidence_digest(&stems(&run_and_output("a", "bc")))
        );
    }

    #[test]
    fn a_stem_is_valid_through_its_expiry_date() {
        let dir = tempfile::tempdir().unwrap();
        let stem = |expires: &str| {
            format!(
                "[[stem]]\nprovenance = \"command\"\nrun = \"x\"\noutput = \"y\"\nobserved = \"2026-10-01\"\nexpires = \"{expires}\"\n"
            )
        };
        let files = [
            record("today", &stem("2026-11-14")),
            record("yesterday", &stem("2026-11-13")),
        ];
        let assessed = assess(dir.path(), &files, &[], TODAY);
        assert_eq!(assessed[0].state, State::Supported);
        assert_eq!(assessed[1].state, State::NeedsRecheck);
        assert_eq!(
            assessed[1].reasons,
            [
                "stem 1 (command): expired on 2026-11-13: run the command again and pipe its output to `epistem stem refresh yesterday 1`"
            ]
        );
    }

    #[test]
    fn a_record_without_stems_is_a_hypothesis() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(states(dir.path(), &[record("r", "")]), [State::Hypothesis]);
    }

    #[test]
    fn a_malformed_record_is_invalid_with_its_issues_as_reasons() {
        let dir = tempfile::tempdir().unwrap();
        let files = [
            record("r", "[[stem]]\nprovenance = \"record\"\n"),
            RecordFile::from_bytes("s".to_owned(), b"not a record\n"),
        ];
        let assessed = assess(dir.path(), &files, &[], TODAY);
        assert_eq!(assessed[0].state, State::Invalid);
        assert_eq!(
            assessed[0].reasons,
            ["stem 1 (record): missing required field `id`"]
        );
        assert_eq!(assessed[1].state, State::Invalid);
    }

    #[test]
    fn an_error_that_the_caller_found_makes_the_record_invalid() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("limits.py"), "MAX_BATCH = 50\n").unwrap();
        let files = [
            record("base", &source_stem("limits.py", "MAX_BATCH = 50")),
            record("rests-on-it", &premise_stem("base")),
            record("other", &source_stem("limits.py", "MAX_BATCH = 50")),
        ];
        let supported = assess(dir.path(), &files, &[], TODAY);
        assert!(
            supported
                .iter()
                .all(|assessment| assessment.state == State::Supported),
            "{supported:?}"
        );

        let found = "stem 1 (source): `limits.py` is ignored by git, so no commit can hold it";
        // One list for each file, and a list that ends early names no error for the rest.
        let errors = [vec![found.to_owned()]];
        let assessed = assess(dir.path(), &files, &errors, TODAY);
        assert_eq!(assessed[0].state, State::Invalid);
        assert_eq!(assessed[0].reasons, [found]);
        // A record that rests on an invalid one needs a recheck, as before.
        assert_eq!(assessed[1].state, State::NeedsRecheck);
        assert_eq!(
            assessed[1].reasons,
            ["stem 1 (record): record `base` is invalid"]
        );
        assert_eq!(assessed[2].state, State::Supported);
    }

    #[test]
    fn staleness_follows_premises_through_a_chain() {
        let dir = tempfile::tempdir().unwrap();
        let files = [
            record("base", &source_stem("gone.rs", "x")),
            record("middle", &premise_stem("base")),
            record("top", &premise_stem("middle")),
            record("orphan", &premise_stem("deleted")),
        ];
        let assessed = assess(dir.path(), &files, &[], TODAY);
        let states: Vec<State> = assessed.iter().map(|assessment| assessment.state).collect();
        assert_eq!(
            states,
            [
                State::NeedsRecheck,
                State::NeedsRecheck,
                State::NeedsRecheck,
                State::NeedsRecheck,
            ]
        );
        assert_eq!(
            assessed[2].reasons,
            ["stem 1 (record): record `middle` needs a recheck"]
        );
        assert_eq!(
            assessed[3].reasons,
            ["stem 1 (record): record `deleted` does not exist"]
        );
    }

    #[test]
    fn a_record_is_supported_only_when_every_premise_rests_on_evidence() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.rs"), "x").unwrap();
        let evidence_and_guess = format!("{}{}", source_stem("a.rs", "x"), premise_stem("guess"));
        let files = [
            record("guess", ""),
            record("conclusion", &premise_stem("guess")),
            record("further", &premise_stem("conclusion")),
            record("mixed", &evidence_and_guess),
            record("evidence", &source_stem("a.rs", "x")),
            record("sound", &premise_stem("evidence")),
            record("chained", &premise_stem("sound")),
        ];
        let assessed = assess(dir.path(), &files, &[], TODAY);
        let states: Vec<State> = assessed.iter().map(|assessment| assessment.state).collect();
        assert_eq!(
            states,
            [
                State::Hypothesis,
                State::Hypothesis,
                State::Hypothesis,
                State::Hypothesis,
                State::Supported,
                State::Supported,
                State::Supported,
            ]
        );
        assert_eq!(
            assessed[1].reasons,
            ["stem 1 (record): record `guess` is a hypothesis"]
        );
        assert_eq!(
            assessed[2].reasons,
            ["stem 1 (record): record `conclusion` is a hypothesis"]
        );
        assert_eq!(
            assessed[3].reasons,
            ["stem 2 (record): record `guess` is a hypothesis"]
        );
        assert_eq!(assessed[6].reasons, Vec::<String>::new());
    }

    #[test]
    fn a_stale_record_that_cites_a_hypothesis_needs_a_recheck() {
        let dir = tempfile::tempdir().unwrap();
        let stale_and_guess = format!("{}{}", source_stem("gone.rs", "x"), premise_stem("guess"));
        let files = [record("guess", ""), record("stale", &stale_and_guess)];
        let assessed = assess(dir.path(), &files, &[], TODAY);
        assert_eq!(assessed[1].state, State::NeedsRecheck);
        assert_eq!(
            assessed[1].reasons,
            [
                "stem 1 (source): `gone.rs` does not exist: if the file moved, cite it where it is now with `epistem stem refresh stale 1 path=<file>`"
            ]
        );
    }

    #[test]
    fn a_conclusion_from_a_malformed_record_needs_a_recheck() {
        let dir = tempfile::tempdir().unwrap();
        let files = [
            RecordFile::from_bytes("broken".to_owned(), b"not a record\n"),
            record("conclusion", &premise_stem("broken")),
        ];
        let assessed = assess(dir.path(), &files, &[], TODAY);
        assert_eq!(assessed[1].state, State::NeedsRecheck);
        assert_eq!(
            assessed[1].reasons,
            ["stem 1 (record): record `broken` is invalid"]
        );
    }

    #[test]
    fn records_that_only_cite_each_other_or_themselves_are_hypotheses() {
        let dir = tempfile::tempdir().unwrap();
        let files = [
            record("a", &premise_stem("b")),
            record("b", &premise_stem("a")),
            record("alone", &premise_stem("alone")),
            record("p", &premise_stem("q")),
            record("q", &premise_stem("r")),
            record("r", &premise_stem("p")),
            record("outside", &premise_stem("a")),
        ];
        let assessed = assess(dir.path(), &files, &[], TODAY);
        for assessment in &assessed {
            assert_eq!(assessment.state, State::Hypothesis);
        }
        let in_turn = |id: &str| {
            format!(
                "stem 1 (record): record `{id}` cites this record in turn, so neither rests on evidence"
            )
        };
        assert_eq!(assessed[0].reasons, [in_turn("b")]);
        assert_eq!(assessed[1].reasons, [in_turn("a")]);
        assert_eq!(
            assessed[2].reasons,
            ["stem 1 (record): the record cites itself"]
        );
        assert_eq!(assessed[3].reasons, [in_turn("q")]);
        assert_eq!(
            assessed[6].reasons,
            ["stem 1 (record): record `a` is a hypothesis"]
        );
    }
}
