//! `epistem new`: writes a record file with the required fields for its stems.
//!
//! Fields the writer has to supply are left empty, and `epistem check` reports each one
//! until it is filled in. `confidence` is never given a default, because it is the
//! writer's judgment.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};

use jiff::civil::Date;

use crate::check;
use crate::date;
use crate::edit;
use crate::error::Error;
use crate::provenance::{DEFAULT_EXPIRY_DAYS, FieldKind, Provenance, field_kind};
use crate::record::{self, Confidence, FENCE, is_slug};
use crate::store::{RecordFile, Store, record_rel_path};

/// What `epistem new` was asked to create.
#[derive(Debug)]
pub(crate) struct Draft<'a> {
    pub(crate) id: &'a str,
    pub(crate) topic: &'a str,
    pub(crate) confidence: Option<Confidence>,
    pub(crate) recheck: Option<&'a str>,
    pub(crate) stems: &'a [Provenance],
    /// The first paragraph of the body.
    pub(crate) claim: Option<&'a str>,
    /// The paragraph after it: the reason for the confidence.
    pub(crate) reason: Option<&'a str>,
}

/// The text of a new record file for `draft`, with `observed` dates set to `today`.
fn template(draft: &Draft, today: Date) -> String {
    let mut lines = vec![
        FENCE.to_owned(),
        format!("id = {}", edit::string(draft.id)),
        format!("topic = {}", edit::string(draft.topic)),
        format!(
            "confidence = {}",
            edit::string(draft.confidence.map_or("", Confidence::name))
        ),
        format!(
            "recheck = {}",
            edit::string(draft.recheck.unwrap_or_default())
        ),
    ];
    for provenance in draft.stems {
        lines.push(String::new());
        lines.push("[[stem]]".to_owned());
        lines.push(format!("provenance = \"{provenance}\""));
        for field in provenance.required() {
            lines.push(format!("{field} = {}", placeholder(field, today)));
        }
        if *provenance == Provenance::Source {
            lines.push("quote = \"\"".to_owned());
            lines.push(
                "# For a file that cannot be quoted, replace quote with sha256 = \"<hex digest>\"."
                    .to_owned(),
            );
        }
    }
    lines.push(FENCE.to_owned());
    for paragraph in [draft.claim, draft.reason].into_iter().flatten() {
        lines.push(String::new());
        lines.push(paragraph.trim().to_owned());
    }
    lines.join("\n") + "\n"
}

/// The value `epistem new` writes for a stem field. Dates are filled in, and everything
/// else is a value that fails `epistem check` until the writer replaces it.
fn placeholder(field: &str, today: Date) -> String {
    match field_kind(field) {
        Some(FieldKind::Date) => {
            let date = if field == "expires" {
                date::days_after(today, DEFAULT_EXPIRY_DAYS).unwrap_or(today)
            } else {
                today
            };
            format!("\"{date}\"")
        }
        Some(FieldKind::Count) => "0".to_owned(),
        _ => "\"\"".to_owned(),
    }
}

/// Whether the record file `text` holds what `draft` asked for.
fn reads_back(text: &str, draft: &Draft) -> bool {
    let Ok(parsed) = record::parse(text, draft.id) else {
        return false;
    };
    let record = &parsed.record;
    let body: Vec<&str> = [draft.claim, draft.reason]
        .into_iter()
        .flatten()
        .map(str::trim)
        .collect();
    // A field that is empty or blank reads back as empty, with an issue of its own.
    let recheck = draft.recheck.unwrap_or_default();
    record.topic == draft.topic
        && record.confidence == draft.confidence
        && (record.recheck == recheck || recheck.trim().is_empty())
        && record.body == body.join("\n\n").trim()
}

/// Creates the record file for `draft` and returns its path relative to the repository
/// root. Fails when the id is not a slug, the topic is unusable, or the record exists.
///
/// Unless the record is a `skeleton`, which is known to be unfinished, it is also not
/// created when the store would then fail `epistem check`: a required field that is
/// empty, a record or a store over its size limit. The error lists the findings.
pub(crate) fn create(
    store: &Store,
    draft: &Draft,
    skeleton: bool,
    today: Date,
) -> Result<String, Error> {
    if !is_slug(draft.id) {
        return Err(Error::Invalid(format!(
            "`{}` is not a valid record id: use lowercase letters and digits joined by single hyphens",
            draft.id
        )));
    }
    if draft.topic.trim().is_empty() || draft.topic.contains('\n') {
        return Err(Error::Invalid(
            "the topic has to be one line that is not empty".to_owned(),
        ));
    }
    let rel_path = record_rel_path(draft.id);
    let text = template(draft, today);
    if !reads_back(&text, draft) {
        return Err(Error::Invalid(format!(
            "{rel_path} was not created: the record did not read back as it was given"
        )));
    }
    if !skeleton {
        let before = store.load()?;
        if before.iter().all(|file| file.file_id != draft.id) {
            let mut after = before.clone();
            after.push(RecordFile::from_bytes(draft.id.to_owned(), text.as_bytes()));
            let errors = check::introduced(store.root(), &before, &after, today)?;
            if !errors.is_empty() {
                return Err(check::refusal(
                    &format!("{rel_path} was not created"),
                    &errors,
                ));
            }
        }
    }
    let dir = store.dir();
    fs::create_dir_all(&dir).map_err(|source| Error::Write { path: dir, source })?;
    let path = store.record_path(draft.id)?;
    let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            return Err(Error::Invalid(format!("{rel_path} already exists")));
        }
        Err(source) => return Err(Error::Write { path, source }),
    };
    file.write_all(text.as_bytes())
        .map_err(|source| Error::Write { path, source })?;
    Ok(rel_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::{self, Value};

    const TODAY: Date = Date::constant(2026, 11, 14);

    fn draft(stems: &[Provenance]) -> Draft<'_> {
        Draft {
            id: "r",
            topic: "a topic",
            confidence: None,
            recheck: None,
            stems,
            claim: None,
            reason: None,
        }
    }

    #[test]
    fn a_new_record_fails_check_only_on_what_the_writer_has_to_supply() {
        let text = template(&draft(&[Provenance::Command]), TODAY);
        let parsed = record::parse(&text, "r").unwrap();
        let messages: Vec<&str> = parsed
            .issues
            .iter()
            .map(|issue| issue.message.as_str())
            .collect();
        assert_eq!(
            messages,
            [
                "`confidence` is empty",
                "`recheck` is empty",
                "the body is empty: its first paragraph states the claim",
                "stem 1 (command): `output` is empty",
                "stem 1 (command): `run` is empty",
            ]
        );
    }

    #[test]
    fn a_claim_and_a_reason_make_a_record_that_needs_nothing_more() {
        let draft = Draft {
            id: "r",
            topic: "a topic",
            confidence: Some(Confidence::Low),
            recheck: Some("Look again."),
            stems: &[],
            claim: Some("The limit is 50.\n"),
            reason: Some("Low: a guess from the name of the constant."),
        };
        let text = template(&draft, TODAY);
        assert!(
            text.ends_with(
                "+++\n\nThe limit is 50.\n\nLow: a guess from the name of the constant.\n"
            ),
            "{text}"
        );
        assert_eq!(record::parse(&text, "r").unwrap().issues, []);
    }

    #[test]
    fn the_optional_assessed_date_is_left_to_the_writer() {
        let text = template(&draft(&[Provenance::Command]), TODAY);
        assert!(!text.contains("assessed"), "{text}");
    }

    #[test]
    fn every_provenance_gets_its_required_fields_and_no_others() {
        for provenance in Provenance::ALL {
            let text = template(&draft(&[provenance]), TODAY);
            let parsed = record::parse(&text, "r").unwrap();
            for issue in &parsed.issues {
                let unfilled = issue.message.contains("is empty")
                    || issue.message.contains("must be an integer");
                assert!(unfilled, "{provenance}: {}", issue.message);
            }
            assert_eq!(parsed.record.stems[0].provenance, Some(provenance));
        }
    }

    #[test]
    fn dates_are_filled_in_with_an_expiry_thirty_days_out() {
        let text = template(&draft(&[Provenance::Post]), TODAY);
        let stem = &record::parse(&text, "r").unwrap().record.stems[0];
        assert_eq!(
            stem.fields.get("observed"),
            Some(&Value::Text("2026-11-14".to_owned()))
        );
        assert_eq!(
            stem.fields.get("expires"),
            Some(&Value::Text("2026-12-14".to_owned()))
        );
    }

    #[test]
    fn text_from_the_command_line_is_escaped() {
        let topic = "the \"fast\" path\\mode";
        let recheck = "grep -n 'x = \"1\"' src/a.rs";
        let draft = Draft {
            id: "r",
            topic,
            confidence: Some(Confidence::High),
            recheck: Some(recheck),
            stems: &[],
            claim: None,
            reason: None,
        };
        let record = record::parse(&template(&draft, TODAY), "r").unwrap().record;
        assert_eq!(record.topic, topic);
        assert_eq!(record.recheck, recheck);
        assert_eq!(record.confidence, Some(Confidence::High));
    }
}
