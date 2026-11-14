//! The state of a record, computed from its stems each time it is read.
//!
//! No status is stored in a record. A record with no stems is a hypothesis. A record
//! needs a recheck when a `source` stem no longer matches its file, a stem is past its
//! `expires` date, or a record it was inferred from is missing or needs a recheck itself.
//! A premise whose text changed while it stayed supported is not detected.

use std::collections::BTreeMap;
use std::fmt;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::Path;

use jiff::civil::Date;
use sha2::{Digest, Sha256};

use crate::date;
use crate::provenance::Provenance;
use crate::record::Stem;
use crate::store::RecordFile;

/// What a reader can do with a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum State {
    /// The file is not a well-formed record. `epistem check` says why.
    Invalid,
    /// The record has no stems: a guess that has not been checked.
    Hypothesis,
    /// The record has stems and none of them is stale.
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

/// A record's state and the reasons for it. `Supported` has no reasons.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Assessment {
    pub(crate) state: State,
    pub(crate) reasons: Vec<String>,
}

/// Collapses runs of whitespace, so that reindenting or rewrapping a file does not break
/// a quote of it.
fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            // Writing to a String cannot fail.
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

/// The ways a `source` stem no longer matches the file it cites under `root`. Empty when
/// it matches, and for a stem that has no valid `path`.
pub(crate) fn source_drift(root: &Path, stem: &Stem) -> Vec<String> {
    let Some(path) = stem.text("path") else {
        return Vec::new();
    };
    let bytes = match fs::read(root.join(path)) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return vec![format!("`{path}` does not exist")];
        }
        Err(err) => return vec![format!("`{path}` cannot be read: {err}")],
    };
    let mut drift = Vec::new();
    if let Some(quote) = stem.text("quote")
        && !normalize(&String::from_utf8_lossy(&bytes)).contains(&normalize(quote))
    {
        drift.push(format!("the quote is not in `{path}`"));
    }
    if let Some(recorded) = stem.text("sha256") {
        let actual = sha256_hex(&bytes);
        if !actual.eq_ignore_ascii_case(recorded) {
            drift.push(format!("the SHA-256 of `{path}` is now {actual}"));
        }
    }
    drift
}

/// The stem's `expires` date when it is before `today`. A stem is valid through its
/// expiry date.
pub(crate) fn expired(stem: &Stem, today: Date) -> Option<&str> {
    let expires = stem.text("expires")?;
    (date::parse(expires)? < today).then_some(expires)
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
/// which `source` stems cite paths from.
pub(crate) fn assess(root: &Path, files: &[RecordFile], today: Date) -> Vec<Assessment> {
    let mut assessments: Vec<Assessment> = files
        .iter()
        .map(|file| assess_alone(root, file, today))
        .collect();
    let position: BTreeMap<&str, usize> = files
        .iter()
        .enumerate()
        .map(|(index, file)| (file.file_id.as_str(), index))
        .collect();
    let premises: Vec<Vec<(String, &str)>> = files
        .iter()
        .map(|file| {
            file.stems()
                .iter()
                .enumerate()
                .filter_map(|(index, stem)| Some((stem.label(index), premise(stem)?)))
                .collect()
        })
        .collect();
    let unusable = |assessments: &[Assessment], id: &str| match position.get(id) {
        None => true,
        Some(index) => matches!(
            assessments[*index].state,
            State::NeedsRecheck | State::Invalid
        ),
    };

    // A stale premise makes its conclusions stale, and theirs in turn. Each pass can only
    // move records from supported to needs-recheck, so the loop ends.
    loop {
        let stale: Vec<usize> = (0..files.len())
            .filter(|index| {
                assessments[*index].state == State::Supported
                    && premises[*index]
                        .iter()
                        .any(|(_, id)| unusable(&assessments, id))
            })
            .collect();
        if stale.is_empty() {
            break;
        }
        for index in stale {
            assessments[index].state = State::NeedsRecheck;
        }
    }

    for (index, record_premises) in premises.iter().enumerate() {
        if assessments[index].state != State::NeedsRecheck {
            continue;
        }
        for (label, id) in record_premises {
            let reason = match position.get(id) {
                None => format!("{label}: record `{id}` does not exist"),
                Some(premise) => match assessments[*premise].state {
                    State::NeedsRecheck => format!("{label}: record `{id}` needs a recheck"),
                    State::Invalid => format!("{label}: record `{id}` is invalid"),
                    State::Hypothesis | State::Supported => continue,
                },
            };
            assessments[index].reasons.push(reason);
        }
    }
    assessments
}

/// A record's state from its own stems, before premises are followed.
fn assess_alone(root: &Path, file: &RecordFile, today: Date) -> Assessment {
    let parsed = match &file.parsed {
        Ok(parsed) => parsed,
        Err(message) => {
            return Assessment {
                state: State::Invalid,
                reasons: vec![message.clone()],
            };
        }
    };
    if !parsed.issues.is_empty() {
        let reasons = parsed
            .issues
            .iter()
            .map(|issue| issue.message.clone())
            .collect();
        return Assessment {
            state: State::Invalid,
            reasons,
        };
    }
    let stems = &parsed.record.stems;
    if stems.is_empty() {
        let reason = "no stems: a hypothesis that has not been checked".to_owned();
        return Assessment {
            state: State::Hypothesis,
            reasons: vec![reason],
        };
    }
    let mut reasons = Vec::new();
    for (index, stem) in stems.iter().enumerate() {
        let label = stem.label(index);
        if stem.provenance == Some(Provenance::Source) {
            reasons.extend(
                source_drift(root, stem)
                    .into_iter()
                    .map(|drift| format!("{label}: {drift}")),
            );
        }
        if let Some(expires) = expired(stem, today) {
            reasons.push(format!("{label}: expired on {expires}"));
        }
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
        assess(root, files, TODAY)
            .into_iter()
            .map(|assessment| assessment.state)
            .collect()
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
        let assessed = assess(dir.path(), &files, TODAY);
        assert_eq!(assessed[0].state, State::NeedsRecheck);
        assert_eq!(
            assessed[0].reasons,
            ["stem 1 (source): the quote is not in `src/net.rs`"]
        );

        fs::remove_file(&code).unwrap();
        let assessed = assess(dir.path(), &files, TODAY);
        assert_eq!(
            assessed[0].reasons,
            ["stem 1 (source): `src/net.rs` does not exist"]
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
        let assessed = assess(dir.path(), &matching[..1], TODAY);
        assert_eq!(assessed[0].state, State::NeedsRecheck);
        assert!(
            assessed[0].reasons[0]
                .starts_with("stem 1 (source): the SHA-256 of `part.step` is now ")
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
        let assessed = assess(dir.path(), &files, TODAY);
        assert_eq!(assessed[0].state, State::Supported);
        assert_eq!(assessed[1].state, State::NeedsRecheck);
        assert_eq!(
            assessed[1].reasons,
            ["stem 1 (command): expired on 2026-11-13"]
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
        let assessed = assess(dir.path(), &files, TODAY);
        assert_eq!(assessed[0].state, State::Invalid);
        assert_eq!(
            assessed[0].reasons,
            ["stem 1 (record): missing required field `id`"]
        );
        assert_eq!(assessed[1].state, State::Invalid);
    }

    #[test]
    fn staleness_follows_premises_through_a_chain() {
        let dir = tempfile::tempdir().unwrap();
        let files = [
            record("base", &source_stem("gone.rs", "x")),
            record("middle", &premise_stem("base")),
            record("top", &premise_stem("middle")),
            record("unrelated", &premise_stem("guess")),
            record("guess", ""),
            record("orphan", &premise_stem("deleted")),
        ];
        let assessed = assess(dir.path(), &files, TODAY);
        let states: Vec<State> = assessed.iter().map(|assessment| assessment.state).collect();
        assert_eq!(
            states,
            [
                State::NeedsRecheck,
                State::NeedsRecheck,
                State::NeedsRecheck,
                State::Supported,
                State::Hypothesis,
                State::NeedsRecheck,
            ]
        );
        assert_eq!(
            assessed[2].reasons,
            ["stem 1 (record): record `middle` needs a recheck"]
        );
        assert_eq!(
            assessed[5].reasons,
            ["stem 1 (record): record `deleted` does not exist"]
        );
    }

    #[test]
    fn a_conclusion_from_a_malformed_record_needs_a_recheck() {
        let dir = tempfile::tempdir().unwrap();
        let files = [
            RecordFile::from_bytes("broken".to_owned(), b"not a record\n"),
            record("conclusion", &premise_stem("broken")),
        ];
        let assessed = assess(dir.path(), &files, TODAY);
        assert_eq!(assessed[1].state, State::NeedsRecheck);
        assert_eq!(
            assessed[1].reasons,
            ["stem 1 (record): record `broken` is invalid"]
        );
    }

    #[test]
    fn records_that_cite_each_other_do_not_loop() {
        let dir = tempfile::tempdir().unwrap();
        let files = [
            record("a", &premise_stem("b")),
            record("b", &premise_stem("a")),
        ];
        assert_eq!(
            states(dir.path(), &files),
            [State::Supported, State::Supported]
        );
    }
}
