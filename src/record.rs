//! Record files: Markdown with TOML front matter between `+++` lines.
//!
//! Parsing is strict about syntax and lenient about content. A file whose front matter
//! cannot be read at all fails with a message. Anything else yields a [`Record`] holding
//! what could be read and a list of [`Issue`]s, so that `epistem check` reports every
//! problem in one run and `epistem list` can still show the record.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::Range;
use std::path::{Component, Path};

use jiff::civil::Date;

use crate::date;
use crate::layout::{ARTIFACTS_DIR, STORE_DIR};
use crate::provenance::{FieldKind, Provenance, field_kind};

pub(crate) const FENCE: &str = "+++";

/// The fields of a record's front matter, in the order of the format.
pub(crate) const RECORD_FIELDS: [&str; 7] = [
    "id",
    "topic",
    "confidence",
    "assessed",
    "judged",
    "recheck",
    "stem",
];

/// The length of `judged`, in hexadecimal characters. 64 bits tell one set of stems from
/// another, which is all the field is for.
pub(crate) const JUDGED_LEN: usize = 16;

/// The writer's judgment of how sure the claim is true today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Confidence {
    Low,
    Medium,
    High,
}

impl Confidence {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        // The variants that clap derives, which leaves none out.
        <Self as clap::ValueEnum>::value_variants()
            .iter()
            .copied()
            .find(|confidence| confidence.name() == name)
    }
}

impl fmt::Display for Confidence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A validated stem field. Dates are kept as `YYYY-MM-DD` text.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Value {
    Text(String),
    Count(i64),
}

/// `fields` holds only the fields that passed validation. A field that was present and
/// invalid is reported as an [`Issue`] and left out.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Stem {
    /// `None` when the `provenance` field is missing or names no provenance.
    pub(crate) provenance: Option<Provenance>,
    pub(crate) fields: BTreeMap<String, Value>,
}

impl Stem {
    /// The text of `field`, or `None` when it is absent, invalid, or not text.
    pub(crate) fn text(&self, field: &str) -> Option<&str> {
        match self.fields.get(field) {
            Some(Value::Text(text)) => Some(text),
            _ => None,
        }
    }

    /// The date in `field`, such as `observed` or `expires`, or `None` when it is absent
    /// or not a date.
    pub(crate) fn date(&self, field: &str) -> Option<Date> {
        self.text(field).and_then(date::parse)
    }

    /// How messages name the stem at 0-based `index`, such as `stem 2 (source)`.
    pub(crate) fn label(&self, index: usize) -> String {
        stem_label(index + 1, self.provenance)
    }
}

/// How messages name the stem numbered `number`, counted from 1.
pub(crate) fn stem_label(number: usize, provenance: Option<Provenance>) -> String {
    match provenance {
        Some(provenance) => format!("stem {number} ({provenance})"),
        None => format!("stem {number}"),
    }
}

/// A missing or invalid text field is an empty string and a missing or invalid
/// `confidence` is `None`. Each such case has an [`Issue`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Record {
    pub(crate) id: String,
    pub(crate) topic: String,
    pub(crate) confidence: Option<Confidence>,
    /// The day the writer last judged `confidence` against the stems. The field is
    /// optional. `None` also when it is present and not a date, which has an [`Issue`].
    pub(crate) assessed: Option<Date>,
    /// A digest of the stems that `confidence` was last judged against, which
    /// `epistem assess` writes. `assessed` is a day, and cannot show that a record was
    /// judged again after its stems changed within one. `None` also when the field is
    /// present and not such a digest, which has an [`Issue`].
    pub(crate) judged: Option<String>,
    pub(crate) recheck: String,
    pub(crate) stems: Vec<Stem>,
    /// The Markdown after the front matter, trimmed.
    pub(crate) body: String,
}

/// Whether an issue is about the record as a whole or about one stem's fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    Record,
    Stem,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Issue {
    pub(crate) scope: Scope,
    pub(crate) message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Parsed {
    pub(crate) record: Record,
    pub(crate) issues: Vec<Issue>,
}

/// Whether `text` is a valid record id: lowercase letters and digits in groups joined by
/// single hyphens.
pub(crate) fn is_slug(text: &str) -> bool {
    !text.is_empty()
        && text.split('-').all(|group| {
            !group.is_empty()
                && group
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}

/// `file_id` is the file name without `.md`, which the record's `id` has to equal.
/// Fails with a message when the front matter fences are missing or the front matter is
/// not valid TOML.
pub(crate) fn parse(text: &str, file_id: &str) -> Result<Parsed, String> {
    let (front, body) = split(text)?;
    let table = front
        .parse::<toml::Table>()
        .map_err(|err| describe_toml_error(front, &err))?;
    let mut issues = Vec::new();
    let mut record_issue = |message: String| {
        issues.push(Issue {
            scope: Scope::Record,
            message,
        });
    };

    for key in table.keys() {
        if !RECORD_FIELDS.contains(&key.as_str()) {
            record_issue(format!("unknown field `{key}`"));
        }
    }

    let id = record_text(&table, "id", &mut record_issue);
    if !id.is_empty() {
        if !is_slug(&id) {
            record_issue(format!(
                "`id` is `{id}`, expected lowercase letters and digits joined by single hyphens"
            ));
        } else if id != file_id {
            record_issue(format!(
                "`id` is `{id}` but the file is named `{file_id}.md`"
            ));
        }
    }

    let topic = record_text(&table, "topic", &mut record_issue);
    if topic.contains('\n') {
        record_issue("`topic` must be a single line".to_owned());
    }

    let confidence_text = record_text(&table, "confidence", &mut record_issue);
    let confidence = Confidence::from_name(&confidence_text);
    if confidence.is_none() && !confidence_text.is_empty() {
        record_issue(format!(
            "`confidence` is `{confidence_text}`, expected one of low, medium, high"
        ));
    }

    let assessed = table.get("assessed").and_then(|value| {
        let date = date_value(value).map(|(date, _)| date);
        if date.is_none() {
            record_issue(not_a_date("assessed"));
        }
        date
    });

    let judged = judged_digest(&table, &mut record_issue);

    let recheck = record_text(&table, "recheck", &mut record_issue);

    let body = body.trim().to_owned();
    if body.is_empty() {
        record_issue("the body is empty: its first paragraph states the claim".to_owned());
    }

    let stems = match table.get("stem") {
        None => Vec::new(),
        Some(toml::Value::Array(items)) => items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| {
                if let toml::Value::Table(stem) = item {
                    Some(parse_stem(index + 1, stem, &mut issues))
                } else {
                    issues.push(Issue {
                        scope: Scope::Stem,
                        message: format!("stem {} must be a table", index + 1),
                    });
                    None
                }
            })
            .collect(),
        Some(_) => {
            issues.push(Issue {
                scope: Scope::Stem,
                message: "`stem` must be an array of tables: write each stem under `[[stem]]`"
                    .to_owned(),
            });
            Vec::new()
        }
    };

    Ok(Parsed {
        record: Record {
            id,
            topic,
            confidence,
            assessed,
            judged,
            recheck,
            stems,
            body,
        },
        issues,
    })
}

/// The byte range of the front matter in `text`, between the two fence lines, and where
/// the text after the closing fence starts.
fn fences(text: &str) -> Result<(Range<usize>, usize), String> {
    let mut lines = text.split_inclusive('\n');
    let first = lines.next().ok_or("the file is empty")?;
    if first.trim_end() != FENCE {
        return Err(format!(
            "the file does not start with a `{FENCE}` front matter line"
        ));
    }
    let front_start = first.len();
    let mut offset = front_start;
    for line in lines {
        if line.trim_end() == FENCE {
            return Ok((front_start..offset, offset + line.len()));
        }
        offset += line.len();
    }
    Err(format!(
        "the front matter is not closed by a `{FENCE}` line"
    ))
}

/// The byte range of the front matter in the record file `text`, without its fence
/// lines. Fails with a message when a fence is missing.
pub(crate) fn front_matter(text: &str) -> Result<Range<usize>, String> {
    fences(text).map(|(front, _)| front)
}

fn split(text: &str) -> Result<(&str, &str), String> {
    let (front, body_start) = fences(text)?;
    Ok((&text[front], &text[body_start..]))
}

/// What to do about front matter that does not parse. The usual cause is a quote or a
/// backslash in a basic string, where each needs an escape.
const TOML_HELP: &str = "Text with quotes or backslashes goes in a literal string, '...' on one line or '''...''' over several, and `epistem stem add` writes a stem for you";

/// A one-line description of a TOML error, with the line number counted in the file.
fn describe_toml_error(front: &str, err: &toml::de::Error) -> String {
    let message = err.message();
    let place = match err.span() {
        Some(span) => {
            let newlines_before = front
                .char_indices()
                .filter(|(offset, character)| *offset < span.start && *character == '\n')
                .count();
            // The front matter starts on line 2, after the opening fence.
            format!(" at line {}", newlines_before + 2)
        }
        None => String::new(),
    };
    format!("the front matter is not valid TOML{place}: {message}. {TOML_HELP}")
}

/// The `judged` field of the record. `None` when it is absent, and when it is not a
/// digest, which is reported.
fn judged_digest(table: &toml::Table, issue: &mut impl FnMut(String)) -> Option<String> {
    match table.get("judged")? {
        toml::Value::String(digest) if is_hex(digest, &[JUDGED_LEN]) => {
            Some(digest.to_ascii_lowercase())
        }
        _ => {
            issue(format!(
                "`judged` must be {JUDGED_LEN} hexadecimal characters: `epistem assess` writes it"
            ));
            None
        }
    }
}

/// A required string field of the record. Returns an empty string and reports an issue
/// when it is missing, empty, or not a string.
fn record_text(table: &toml::Table, name: &str, issue: &mut impl FnMut(String)) -> String {
    match table.get(name) {
        None => issue(format!("missing `{name}`")),
        Some(toml::Value::String(text)) if text.trim().is_empty() => {
            issue(format!("`{name}` is empty"));
        }
        // The topic is the end of the record's line in the index, where a tool that
        // trims lines would take the whitespace away and leave the two different.
        Some(toml::Value::String(text)) if name == "topic" && text.trim() != text => {
            issue(format!(
                "`{name}` starts or ends with whitespace: remove it"
            ));
            return text.trim().to_owned();
        }
        Some(toml::Value::String(text)) => return text.clone(),
        Some(_) => issue(format!("`{name}` must be a string")),
    }
    String::new()
}

/// Reads the stem numbered `number` (from 1), reporting every problem with its fields.
fn parse_stem(number: usize, table: &toml::Table, issues: &mut Vec<Issue>) -> Stem {
    let mut stem_issue = |message: String| {
        issues.push(Issue {
            scope: Scope::Stem,
            message,
        });
    };

    let provenance = match table.get("provenance") {
        None => {
            stem_issue(format!("stem {number}: missing `provenance`"));
            None
        }
        Some(toml::Value::String(name)) => {
            let provenance = Provenance::from_name(name);
            if provenance.is_none() {
                let known: Vec<_> = Provenance::all().iter().map(|known| known.name()).collect();
                stem_issue(format!(
                    "stem {number}: unknown provenance `{name}`, expected one of {}",
                    known.join(", ")
                ));
            }
            provenance
        }
        Some(_) => {
            stem_issue(format!("stem {number}: `provenance` must be a string"));
            None
        }
    };
    let label = stem_label(number, provenance);

    let mut fields = BTreeMap::new();
    let mut present = BTreeSet::new();
    for (name, value) in table {
        if name == "provenance" {
            continue;
        }
        present.insert(name.as_str());
        let Some(kind) = field_kind(name) else {
            stem_issue(format!("{label}: unknown field `{name}`"));
            continue;
        };
        match convert(kind, name, value) {
            Ok(value) => {
                fields.insert(name.clone(), value);
            }
            Err(message) => stem_issue(format!("{label}: {message}")),
        }
    }

    if let Some(provenance) = provenance {
        for required in provenance.required() {
            if present.contains(required) {
                continue;
            }
            match provenance.in_place_of(required) {
                Some((stand_in, _)) if present.contains(stand_in) => {}
                Some((stand_in, purpose)) => stem_issue(format!(
                    "{label}: missing `{required}`, or `{stand_in}` {purpose}"
                )),
                None => stem_issue(format!("{label}: missing required field `{required}`")),
            }
        }
        if provenance == Provenance::Source {
            source_evidence(&label, &present, &mut stem_issue);
        }
    }
    if present.contains("artifact") != present.contains("key") {
        stem_issue(format!("{label}: `artifact` and `key` are given together"));
    }
    let date_of = |name: &str| match fields.get(name) {
        Some(Value::Text(text)) => date::parse(text).map(|date| (date, text.as_str())),
        _ => None,
    };
    if let (Some((observed, observed_text)), Some((expires, expires_text))) =
        (date_of("observed"), date_of("expires"))
        && expires < observed
    {
        stem_issue(format!(
            "{label}: `expires` ({expires_text}) is before `observed` ({observed_text})"
        ));
    }

    Stem { provenance, fields }
}

/// What a `source` stem holds about the text it cites: a `quote` of it, the `sha256` of a
/// file that cannot be quoted, or a text that is `absent` from it. A stem without `path`
/// cites a commit's message, which has no digest.
fn source_evidence(label: &str, present: &BTreeSet<&str>, issue: &mut impl FnMut(String)) {
    let has = |name: &str| present.contains(name);
    if !Provenance::Source.evidence().any(has) {
        issue(format!(
            "{label}: missing `quote`, or `sha256` for a file that cannot be quoted, or `absent` for a text the file does not have"
        ));
    }
    if has("sha256") && !has("path") && has("rev") {
        issue(format!(
            "{label}: `sha256` is the digest of a file and needs `path`"
        ));
    }
}

/// A date field's value and its `YYYY-MM-DD` text. A TOML local date is accepted as well
/// as a string, since a writer who knows TOML may leave the quotes off.
fn date_value(value: &toml::Value) -> Option<(Date, String)> {
    let text = match value {
        toml::Value::String(text) => text.clone(),
        toml::Value::Datetime(datetime) if datetime.time.is_none() && datetime.offset.is_none() => {
            datetime.to_string()
        }
        _ => return None,
    };
    Some((date::parse(&text)?, text))
}

fn not_a_date(name: &str) -> String {
    format!("`{name}` must be a date in YYYY-MM-DD form")
}

fn convert(kind: FieldKind, name: &str, value: &toml::Value) -> Result<Value, String> {
    match kind {
        FieldKind::Count => match value {
            toml::Value::Integer(count) if *count >= 1 => Ok(Value::Count(*count)),
            _ => Err(format!("`{name}` must be an integer of at least 1")),
        },
        FieldKind::Date => match date_value(value) {
            Some((_, text)) => Ok(Value::Text(text)),
            None => Err(not_a_date(name)),
        },
        FieldKind::Text
        | FieldKind::Sha256
        | FieldKind::Commit
        | FieldKind::RepoPath
        | FieldKind::ArtifactPath => {
            let toml::Value::String(text) = value else {
                return Err(format!("`{name}` must be a string"));
            };
            if text.trim().is_empty() {
                return Err(format!("`{name}` is empty"));
            }
            if kind == FieldKind::RepoPath && is_in_store(text) {
                // A stem that quotes its own record always finds the quote, and a quote
                // of another record says less than a `record` stem naming it.
                return Err(format!(
                    "`{name}` is inside `{STORE_DIR}/`: cite a record with a `record` stem and an artifact with `artifact` and `key`"
                ));
            }
            let valid = match kind {
                FieldKind::Sha256 => is_hex(text, &[64]),
                FieldKind::Commit => is_hex(text, &[40, 64]),
                FieldKind::RepoPath => stays_inside(text),
                FieldKind::ArtifactPath => {
                    stays_inside(text)
                        && Path::new(text)
                            .strip_prefix(ARTIFACTS_DIR)
                            .is_ok_and(|rest| rest.components().count() >= 1)
                }
                _ => true,
            };
            if valid {
                Ok(Value::Text(text.clone()))
            } else {
                Err(match kind {
                    FieldKind::Sha256 => format!("`{name}` must be 64 hexadecimal characters"),
                    // A name such as `HEAD` or a short id can come to mean another commit.
                    FieldKind::Commit => format!(
                        "`{name}` must be a full commit id of 40 hexadecimal characters: `epistem stem add` writes it from any revision"
                    ),
                    FieldKind::RepoPath => {
                        format!("`{name}` must be a path relative to the repository root")
                    }
                    _ => format!("`{name}` must be a path under `{ARTIFACTS_DIR}/`"),
                })
            }
        }
    }
}

/// Whether `text` is hexadecimal digits and has one of `lengths`.
fn is_hex(text: &str, lengths: &[usize]) -> bool {
    lengths.contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Whether a path relative to the repository root is in the store directory. The name is
/// compared without regard to case, since the default macOS and Windows filesystems
/// would open the same directory.
fn is_in_store(path: &str) -> bool {
    Path::new(path).components().next().is_some_and(|first| {
        first
            .as_os_str()
            .to_str()
            .is_some_and(|name| name.eq_ignore_ascii_case(STORE_DIR))
    })
}

/// Whether a relative path has only normal components, so that joining it to a directory
/// cannot leave that directory.
pub(crate) fn stays_inside(path: &str) -> bool {
    Path::new(path)
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provenance::testing::required_fields;

    const SHA: &str = "72ace137e39018f25a67e0290da3ec8f2319a75b1aea7cb9812c1128e0591942";
    const COMMIT: &str = "93222dc0b1a2c3d4e5f60718293a4b5c6d7e8f90";

    /// The example record in `documentation/design.md` with a `document` stem added and a
    /// real digest in the key.
    fn spec_example() -> String {
        format!(
            r#"+++
id = "sleep-current-rev-b"
topic = "sleep current of the rev B board"
confidence = "medium"
recheck = "Measure VBAT current in System OFF with the power profiler, 60 s average."

[[stem]]
provenance = "document"
title = "XYZ1234 product specification"
revision = "1.8"
locator = "section 5.2.1"
quote = "System OFF current, no RAM retention: 0.4 uA (typ)"
observed = "2026-11-14"

[[stem]]
provenance = "measurement"
instrument = "PPK2, source meter mode, 3.0 V"
method = "Board in System OFF, debugger detached, 60 s average"
value = "1.9 uA"
uncertainty = "+/- 0.2 uA, instrument resolution"
samples = 1
by = "human"
observed = "2026-11-14"
artifact = ".artifacts/sleep-current-rev-b/system-off.ppk2"
key = "SHA256E-s48213--{SHA}.ppk2"
+++

The rev B board draws about 1.9 uA in System OFF, 1.5 uA above the SoC's typical figure.

Confidence is medium: one board and one run.
"#
        )
    }

    fn sample_value(field: &str) -> String {
        match field_kind(field).unwrap() {
            FieldKind::Date => "\"2026-11-14\"".to_owned(),
            FieldKind::Count => "3".to_owned(),
            FieldKind::Sha256 => format!("\"{SHA}\""),
            FieldKind::Commit => format!("\"{COMMIT}\""),
            FieldKind::RepoPath => "\"src/main.rs\"".to_owned(),
            FieldKind::ArtifactPath => "\".artifacts/r/a.bin\"".to_owned(),
            FieldKind::Text => "\"x\"".to_owned(),
        }
    }

    /// A record with one stem of `provenance` that has every required field except `omit`.
    fn record_with_stem(provenance: Provenance, omit: Option<&str>) -> String {
        let mut names = required_fields(provenance).to_vec();
        if provenance == Provenance::Source {
            names.push("quote");
        }
        let fields = names
            .iter()
            .filter(|name| Some(**name) != omit)
            .map(|name| format!("{name} = {}\n", sample_value(name)))
            .collect::<Vec<_>>()
            .concat();
        record_with_stems(&format!(
            "[[stem]]\nprovenance = \"{provenance}\"\n{fields}"
        ))
    }

    fn record_with_stems(stems: &str) -> String {
        format!(
            "+++\nid = \"r\"\ntopic = \"t\"\nconfidence = \"low\"\nrecheck = \"c\"\n{stems}+++\n\nA claim.\n"
        )
    }

    fn messages(text: &str, file_id: &str) -> Vec<String> {
        parse(text, file_id)
            .unwrap()
            .issues
            .into_iter()
            .map(|issue| issue.message)
            .collect()
    }

    #[test]
    fn reads_the_spec_example() {
        let parsed = parse(&spec_example(), "sleep-current-rev-b").unwrap();
        assert_eq!(parsed.issues, []);
        let record = parsed.record;
        assert_eq!(record.id, "sleep-current-rev-b");
        assert_eq!(record.topic, "sleep current of the rev B board");
        assert_eq!(record.confidence, Some(Confidence::Medium));
        assert!(
            record
                .body
                .starts_with("The rev B board draws about 1.9 uA")
        );
        assert!(record.body.ends_with("one board and one run."));
        assert_eq!(record.stems.len(), 2);
        assert_eq!(record.stems[0].provenance, Some(Provenance::Document));
        assert_eq!(record.stems[0].text("revision"), Some("1.8"));
        assert_eq!(
            record.stems[1].fields.get("samples"),
            Some(&Value::Count(1))
        );
        assert_eq!(
            record.stems[1].text("artifact"),
            Some(".artifacts/sleep-current-rev-b/system-off.ppk2")
        );
    }

    #[test]
    fn a_stem_gives_its_dates() {
        // A date written bare, as TOML allows, reads the same as one in quotes.
        let stem = "[[stem]]\nprovenance = \"command\"\nrun = \"x\"\noutput = \"o\"\nobserved = \"2026-11-01\"\nexpires = 2026-12-01\n";
        let parsed = parse(&record_with_stems(stem), "r").unwrap();
        assert_eq!(parsed.issues, []);
        let stem = &parsed.record.stems[0];
        assert_eq!(stem.date("observed"), date::parse("2026-11-01"));
        assert_eq!(stem.date("expires"), date::parse("2026-12-01"));
        assert_eq!(stem.date("run"), None);
        assert_eq!(stem.date("assessed"), None);
    }

    #[test]
    fn a_record_without_stems_is_valid() {
        let parsed = parse(&record_with_stems(""), "r").unwrap();
        assert_eq!(parsed.issues, []);
        assert_eq!(parsed.record.stems, []);
    }

    #[test]
    fn each_provenance_accepts_its_required_fields() {
        for &provenance in Provenance::all() {
            assert_eq!(
                messages(&record_with_stem(provenance, None), "r"),
                Vec::<String>::new(),
                "{provenance}"
            );
        }
    }

    #[test]
    fn each_missing_required_field_is_reported() {
        for &provenance in Provenance::all() {
            for field in required_fields(provenance) {
                let found = messages(&record_with_stem(provenance, Some(field)), "r");
                let expected = match (provenance, *field) {
                    (Provenance::Source, "path") => {
                        "stem 1 (source): missing `path`, or `rev` for a quote of a commit's message"
                            .to_owned()
                    }
                    (Provenance::Document, "quote") => {
                        "stem 1 (document): missing `quote`, or `reading` for what was read from a figure"
                            .to_owned()
                    }
                    _ => format!("stem 1 ({provenance}): missing required field `{field}`"),
                };
                assert_eq!(found, [expected], "{provenance} without {field}");
            }
        }
    }

    #[test]
    fn a_message_stem_needs_an_expiry_and_a_document_stem_does_not() {
        let fields = "quote = \"q\"\nobserved = \"2026-11-14\"\n";
        let message =
            format!("[[stem]]\nprovenance = \"message\"\nwho = \"a\"\nwhere = \"chat\"\n{fields}");
        assert_eq!(
            messages(&record_with_stems(&message), "r"),
            ["stem 1 (message): missing required field `expires`"]
        );
        let document = format!(
            "[[stem]]\nprovenance = \"document\"\ntitle = \"a\"\nrevision = \"1\"\nlocator = \"p. 2\"\n{fields}"
        );
        assert_eq!(
            messages(&record_with_stems(&document), "r"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_source_stem_needs_a_quote_a_hash_or_an_absent_text() {
        let neither = "[[stem]]\nprovenance = \"source\"\npath = \"a.c\"\n";
        assert_eq!(
            messages(&record_with_stems(neither), "r"),
            [
                "stem 1 (source): missing `quote`, or `sha256` for a file that cannot be quoted, or `absent` for a text the file does not have"
            ]
        );
        let absent = format!("{neither}absent = \"import yaml\"\n");
        assert_eq!(
            messages(&record_with_stems(&absent), "r"),
            Vec::<String>::new()
        );
        let hashed = format!("{neither}sha256 = \"{SHA}\"\n");
        assert_eq!(
            messages(&record_with_stems(&hashed), "r"),
            Vec::<String>::new()
        );
        let short = format!("{neither}sha256 = \"abc123\"\n");
        assert_eq!(
            messages(&record_with_stems(&short), "r"),
            ["stem 1 (source): `sha256` must be 64 hexadecimal characters"]
        );
    }

    #[test]
    fn a_source_stem_cites_a_commit_by_its_full_id() {
        let pinned = |fields: &str| {
            record_with_stems(&format!(
                "[[stem]]\nprovenance = \"source\"\n{fields}quote = \"q\"\n"
            ))
        };
        let file = format!("path = \"a.c\"\nrev = \"{COMMIT}\"\n");
        assert_eq!(messages(&pinned(&file), "r"), Vec::<String>::new());
        // Without `path` the quote is of the commit's message.
        let message = format!("rev = \"{COMMIT}\"\n");
        let parsed = parse(&pinned(&message), "r").unwrap();
        assert_eq!(parsed.issues, []);
        assert_eq!(parsed.record.stems[0].text("rev"), Some(COMMIT));
        assert_eq!(
            messages(&pinned(&format!("rev = \"{SHA}\"\n")), "r"),
            Vec::<String>::new()
        );

        for moving in ["HEAD", "main", "93222dc", "v0.1.0"] {
            assert_eq!(
                messages(
                    &pinned(&format!("path = \"a.c\"\nrev = \"{moving}\"\n")),
                    "r"
                ),
                [
                    "stem 1 (source): `rev` must be a full commit id of 40 hexadecimal characters: `epistem stem add` writes it from any revision"
                ],
                "{moving}"
            );
        }
        assert_eq!(
            messages(&pinned(""), "r"),
            ["stem 1 (source): missing `path`, or `rev` for a quote of a commit's message"]
        );
        // A commit's message has no digest.
        let hashed =
            format!("[[stem]]\nprovenance = \"source\"\nrev = \"{COMMIT}\"\nsha256 = \"{SHA}\"\n");
        assert_eq!(
            messages(&record_with_stems(&hashed), "r"),
            ["stem 1 (source): `sha256` is the digest of a file and needs `path`"]
        );
    }

    #[test]
    fn a_document_stem_holds_a_quote_or_a_reading() {
        let stem = |evidence: &str| {
            record_with_stems(&format!(
                "[[stem]]\nprovenance = \"document\"\ntitle = \"schematic\"\nrevision = \"B2\"\nlocator = \"sheet 3\"\n{evidence}observed = \"2026-11-14\"\n"
            ))
        };
        assert_eq!(
            messages(
                &stem("reading = \"EN is tied to VBAT through R12.\"\n"),
                "r"
            ),
            Vec::<String>::new()
        );
        assert_eq!(
            messages(&stem(""), "r"),
            ["stem 1 (document): missing `quote`, or `reading` for what was read from a figure"]
        );
        // A message is words, and has to be quoted.
        let message = "[[stem]]\nprovenance = \"message\"\nwho = \"a\"\nwhere = \"chat\"\nreading = \"r\"\nobserved = \"2026-11-14\"\nexpires = \"2026-12-14\"\n";
        assert_eq!(
            messages(&record_with_stems(message), "r"),
            ["stem 1 (message): missing required field `quote`"]
        );
    }

    #[test]
    fn hypothesis_is_not_a_provenance() {
        let found = messages(
            &record_with_stems("[[stem]]\nprovenance = \"hypothesis\"\n"),
            "r",
        );
        assert_eq!(found.len(), 1);
        assert!(
            found[0].starts_with("stem 1: unknown provenance `hypothesis`"),
            "{found:?}"
        );
    }

    #[test]
    fn a_stem_without_provenance_is_reported() {
        assert_eq!(
            messages(&record_with_stems("[[stem]]\nid = \"other\"\n"), "r"),
            ["stem 1: missing `provenance`"]
        );
    }

    #[test]
    fn empty_and_mistyped_fields_are_reported_once() {
        let stem = "[[stem]]\nprovenance = \"record\"\nid = \"\"\n";
        assert_eq!(
            messages(&record_with_stems(stem), "r"),
            ["stem 1 (record): `id` is empty"]
        );
        let stem = "[[stem]]\nprovenance = \"record\"\nid = 7\n";
        assert_eq!(
            messages(&record_with_stems(stem), "r"),
            ["stem 1 (record): `id` must be a string"]
        );
    }

    #[test]
    fn unknown_stem_fields_are_reported() {
        let stem = "[[stem]]\nprovenance = \"record\"\nid = \"other\"\nexpries = \"2026-12-01\"\n";
        assert_eq!(
            messages(&record_with_stems(stem), "r"),
            ["stem 1 (record): unknown field `expries`"]
        );
    }

    #[test]
    fn dates_are_validated_and_bare_toml_dates_are_accepted() {
        let stem = "[[stem]]\nprovenance = \"record\"\nid = \"other\"\n";
        let invalid = format!("{stem}expires = \"2026-02-30\"\n");
        assert_eq!(
            messages(&record_with_stems(&invalid), "r"),
            ["stem 1 (record): `expires` must be a date in YYYY-MM-DD form"]
        );
        let bare = format!("{stem}expires = 2026-12-01\n");
        let parsed = parse(&record_with_stems(&bare), "r").unwrap();
        assert_eq!(parsed.issues, []);
        assert_eq!(parsed.record.stems[0].text("expires"), Some("2026-12-01"));
        let with_time = format!("{stem}expires = 2026-12-01T10:00:00\n");
        assert_eq!(messages(&record_with_stems(&with_time), "r").len(), 1);
    }

    #[test]
    fn a_sample_count_below_one_is_reported() {
        let text =
            record_with_stem(Provenance::Measurement, None).replace("samples = 3", "samples = 0");
        assert_eq!(
            messages(&text, "r"),
            ["stem 1 (measurement): `samples` must be an integer of at least 1"]
        );
    }

    #[test]
    fn artifact_and_key_are_given_together() {
        let stem = "[[stem]]\nprovenance = \"record\"\nid = \"other\"\nartifact = \".artifacts/r/a.bin\"\n";
        assert_eq!(
            messages(&record_with_stems(stem), "r"),
            ["stem 1 (record): `artifact` and `key` are given together"]
        );
        let stem =
            "[[stem]]\nprovenance = \"record\"\nid = \"other\"\nkey = \"SHA256E-s1--00.bin\"\n";
        assert_eq!(
            messages(&record_with_stems(stem), "r"),
            ["stem 1 (record): `artifact` and `key` are given together"]
        );
    }

    #[test]
    fn paths_that_leave_their_directory_are_rejected() {
        for path in ["../outside.c", "/etc/passwd", "src/../../x"] {
            let stem =
                format!("[[stem]]\nprovenance = \"source\"\npath = \"{path}\"\nquote = \"q\"\n");
            assert_eq!(
                messages(&record_with_stems(&stem), "r"),
                ["stem 1 (source): `path` must be a path relative to the repository root"],
                "{path}"
            );
        }
        for artifact in ["a.bin", ".artifacts", ".artifacts/../a.bin"] {
            let stem = format!(
                "[[stem]]\nprovenance = \"record\"\nid = \"o\"\nartifact = \"{artifact}\"\nkey = \"k\"\n"
            );
            assert_eq!(
                messages(&record_with_stems(&stem), "r"),
                ["stem 1 (record): `artifact` must be a path under `.artifacts/`"],
                "{artifact}"
            );
        }
    }

    #[test]
    fn a_source_stem_cannot_cite_a_file_in_the_store() {
        let stem = |path: &str| {
            record_with_stems(&format!(
                "[[stem]]\nprovenance = \"source\"\npath = \"{path}\"\nquote = \"q\"\n"
            ))
        };
        for path in [
            "epistem/r.md",
            "epistem/other.md",
            "epistem/.artifacts/r/a.bin",
            "Epistem/r.md",
        ] {
            assert_eq!(
                messages(&stem(path), "r"),
                [
                    "stem 1 (source): `path` is inside `epistem/`: cite a record with a `record` stem and an artifact with `artifact` and `key`"
                ],
                "{path}"
            );
        }
        // A directory whose name only starts the same way is not the store.
        assert_eq!(
            messages(&stem("epistemology/notes.txt"), "r"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn an_expiry_before_the_observation_is_reported() {
        let stem = |observed: &str, expires: &str| {
            record_with_stems(&format!(
                "[[stem]]\nprovenance = \"command\"\nrun = \"x\"\noutput = \"y\"\nobserved = \"{observed}\"\nexpires = \"{expires}\"\n"
            ))
        };
        assert_eq!(
            messages(&stem("2027-01-01", "2026-12-01"), "r"),
            ["stem 1 (command): `expires` (2026-12-01) is before `observed` (2027-01-01)"]
        );
        assert_eq!(
            messages(&stem("2026-12-01", "2026-12-01"), "r"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn record_fields_are_validated() {
        let text = "+++\nid = \"Other_Name\"\ntopic = \"\"\nconfidence = \"certain\"\nowner = \"x\"\n+++\n";
        assert_eq!(
            messages(text, "r"),
            [
                "unknown field `owner`",
                "`id` is `Other_Name`, expected lowercase letters and digits joined by single hyphens",
                "`topic` is empty",
                "`confidence` is `certain`, expected one of low, medium, high",
                "missing `recheck`",
                "the body is empty: its first paragraph states the claim",
            ]
        );
    }

    #[test]
    fn assessed_is_optional_and_a_date_in_a_string_or_bare() {
        let without = parse(&record_with_stems(""), "r").unwrap();
        assert_eq!(without.issues, []);
        assert_eq!(without.record.assessed, None);

        let with = |assessed: &str| {
            record_with_stems("").replace("recheck = ", &format!("{assessed}\nrecheck = "))
        };
        let quoted = parse(&with("assessed = \"2026-11-02\""), "r").unwrap();
        assert_eq!(quoted.issues, []);
        assert_eq!(quoted.record.assessed, date::parse("2026-11-02"));
        let bare = parse(&with("assessed = 2026-11-02"), "r").unwrap();
        assert_eq!(bare.issues, []);
        assert_eq!(bare.record.assessed, date::parse("2026-11-02"));

        for invalid in [
            "assessed = \"yesterday\"",
            "assessed = \"\"",
            "assessed = 20261102",
            "assessed = 2026-11-02T10:00:00",
        ] {
            let parsed = parse(&with(invalid), "r").unwrap();
            assert_eq!(parsed.record.assessed, None, "{invalid}");
            assert_eq!(
                messages(&with(invalid), "r"),
                ["`assessed` must be a date in YYYY-MM-DD form"],
                "{invalid}"
            );
        }
    }

    #[test]
    fn judged_is_optional_and_a_digest_of_sixteen_hexadecimal_characters() {
        let with = |judged: &str| {
            record_with_stems("").replace("recheck = ", &format!("{judged}\nrecheck = "))
        };
        let parsed = parse(&with("judged = \"9C1F0a3be2d47c55\""), "r").unwrap();
        assert_eq!(parsed.issues, []);
        assert_eq!(parsed.record.judged.as_deref(), Some("9c1f0a3be2d47c55"));
        assert_eq!(
            parse(&record_with_stems(""), "r").unwrap().record.judged,
            None
        );

        for invalid in [
            "judged = \"\"",
            "judged = \"9c1f0a3be2d47c5\"",
            "judged = \"9c1f0a3be2d47c55ff\"",
            "judged = \"today, by reading\"",
            "judged = 2026-11-14",
            "judged = true",
        ] {
            let parsed = parse(&with(invalid), "r").unwrap();
            assert_eq!(parsed.record.judged, None, "{invalid}");
            assert_eq!(
                messages(&with(invalid), "r"),
                ["`judged` must be 16 hexadecimal characters: `epistem assess` writes it"],
                "{invalid}"
            );
        }
    }

    #[test]
    fn the_id_has_to_match_the_file_name() {
        assert_eq!(
            messages(&record_with_stems(""), "renamed"),
            ["`id` is `r` but the file is named `renamed.md`"]
        );
    }

    #[test]
    fn slugs() {
        for valid in ["a", "sleep-current-rev-b", "x86-64"] {
            assert!(is_slug(valid), "{valid}");
        }
        for invalid in [
            "",
            "-a",
            "a-",
            "a--b",
            "A",
            "a_b",
            "a b",
            "a/b",
            "caf\u{e9}",
        ] {
            assert!(!is_slug(invalid), "{invalid}");
        }
    }

    #[test]
    fn missing_fences_fail() {
        assert_eq!(parse("", "r"), Err("the file is empty".to_owned()));
        assert_eq!(
            parse("# Notes\n", "r"),
            Err("the file does not start with a `+++` front matter line".to_owned())
        );
        assert_eq!(
            parse("+++\nid = \"r\"\n\nA claim.\n", "r"),
            Err("the front matter is not closed by a `+++` line".to_owned())
        );
    }

    #[test]
    fn toml_errors_give_the_line_in_the_file() {
        let err = parse("+++\nid = \"r\"\ntopic = \n+++\n", "r").unwrap_err();
        assert!(
            err.starts_with("the front matter is not valid TOML at line 3: "),
            "{err}"
        );
    }

    #[test]
    fn windows_line_endings_are_read() {
        let text = record_with_stems("").replace('\n', "\r\n");
        let parsed = parse(&text, "r").unwrap();
        assert_eq!(parsed.issues, []);
        assert_eq!(parsed.record.body, "A claim.");
    }
}
