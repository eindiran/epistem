//! `epistem new`: writes a record file with the required fields for its stems.
//!
//! Fields the writer has to supply are left empty, and `epistem check` reports each one
//! until it is filled in. `confidence` is never given a default, because it is the
//! writer's judgment.

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;

use jiff::civil::Date;

use crate::content;
use crate::date;
use crate::edit;
use crate::error::Error;
use crate::index;
use crate::layout::AGENTS_FILE;
use crate::provenance::{DEFAULT_EXPIRY_DAYS, FieldKind, Provenance, field_kind};
use crate::record::{self, Confidence, FENCE, is_slug};
use crate::store::{self, RecordFile, Store, record_rel_path};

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

/// The widest line of a body paragraph that `epistem new` wraps. Markdown that people
/// write in this repository is wrapped near this width.
const BODY_WIDTH: usize = 88;

/// Whether a line that starts with `word` would start a Markdown block: a list item, a
/// heading, a rule, a quote, a code fence, or an HTML block. Such a word stays at the end
/// of the line before it.
fn starts_block(word: &str) -> bool {
    let number = word.strip_suffix(['.', ')']).unwrap_or_default();
    word.chars()
        .all(|mark| ['-', '+', '*', '=', '_', '#'].contains(&mark))
        || word.starts_with(['>', '<'])
        || word.starts_with("```")
        || word.starts_with("~~~")
        || (!number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit()))
}

/// The words of `line`, with a code span that has spaces in it as one word, so that a
/// command or a setting stays on one line where a search finds it.
/// The spacing inside a code span is kept: it can be part of what the span shows.
fn words(line: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut in_span = false;
    for character in line.chars() {
        if character == '`' {
            in_span = !in_span;
        }
        if in_span || !character.is_whitespace() {
            word.push(character);
        } else if !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
    }
    if !word.is_empty() {
        // A span that is never closed runs to the end of the line.
        words.push(word.trim_end().to_owned());
    }
    words
}

/// `line` broken at spaces into lines of at most [`BODY_WIDTH`] characters. A word longer
/// than that gets a line of its own.
fn wrap_line(line: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for word in words(line) {
        match lines.last_mut() {
            Some(last)
                if starts_block(&word)
                    || last.chars().count() + 1 + word.chars().count() <= BODY_WIDTH =>
            {
                last.push(' ');
                last.push_str(&word);
            }
            _ => lines.push(word),
        }
    }
    lines.join("\n")
}

/// The body text `given` on the command line as it is written to the record. A paragraph
/// given as one line is wrapped. Lines that the writer broke are kept, since they may be
/// a list, a table, or code, and so is all of a text with a code fence in it.
pub(crate) fn wrapped(given: &str) -> String {
    let given = given.trim();
    let fenced =
        |line: &str| line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~");
    if given.lines().any(fenced) {
        return given.to_owned();
    }
    let mut lines: Vec<String> = Vec::new();
    let mut all = given.lines().peekable();
    let mut after_blank = true;
    while let Some(line) = all.next() {
        let before_blank = all.peek().is_none_or(|next| next.trim().is_empty());
        // A paragraph of one line, not indented as code is.
        let alone = after_blank && before_blank && !line.starts_with([' ', '\t']);
        lines.push(if alone {
            wrap_line(line)
        } else {
            line.to_owned()
        });
        after_blank = line.trim().is_empty();
    }
    lines.join("\n")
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
        lines.push(wrapped(paragraph));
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
    let body: Vec<String> = [draft.claim, draft.reason]
        .into_iter()
        .flatten()
        .map(wrapped)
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
/// Unless the record is a `skeleton`, it is also not created when the store would then
/// fail `epistem check`. The error lists the findings.
fn create(store: &Store, draft: &Draft, skeleton: bool, today: Date) -> Result<String, Error> {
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
        let files = store.load()?;
        if files.iter().all(|file| file.file_id != draft.id) {
            let mut ids: BTreeSet<&str> = files.iter().map(|file| file.file_id.as_str()).collect();
            ids.insert(draft.id);
            let record = RecordFile::from_bytes(draft.id.to_owned(), text.as_bytes());
            let errors = content::introduced(store.root(), &ids, None, &record, today)?;
            if !errors.is_empty() {
                return Err(content::refusal(
                    &format!("{rel_path} was not created"),
                    &errors,
                ));
            }
        }
    }
    let dir = store.dir();
    fs::create_dir_all(&dir).map_err(|source| Error::Write { path: dir, source })?;
    if !store::create_file(&store.record_path(draft.id)?, &text)? {
        return Err(Error::Invalid(format!("{rel_path} already exists")));
    }
    Ok(rel_path)
}

/// `epistem new`: creates the record and lists it in the block. `skeleton` says that the
/// record is written with fields left empty.
pub(crate) fn new(
    store: &Store,
    draft: &Draft,
    skeleton: bool,
    today: Date,
    out: &mut dyn Write,
) -> Result<(), Error> {
    // Held from the checks on the new record until the block lists it.
    let _lock = store.lock()?;
    // A record that the block cannot list would start with an error about the block.
    store::require_writable(&store.agents_path())?;
    let path = create(store, draft, skeleton, today)?;
    writeln!(out, "created {path}").map_err(Error::Output)?;
    // The record is listed at once, so that it does not start with an error about the
    // block. Another record without a usable topic stops the block from being written,
    // and `epistem check` reports that record.
    let listed = match index::write(store) {
        Ok(_) => format!("listed it in {AGENTS_FILE}"),
        Err(err) => format!(
            "{AGENTS_FILE} was not updated ({}): run `epistem index` once that is fixed",
            err.chain()
        ),
    };
    let id = draft.id;
    let next = if skeleton {
        format!(
            "Fill in what `epistem check` reports as empty or missing. In the body, the claim\n\
             comes first and the reason for the confidence after it.\n\
             `epistem stem add {id} <provenance> name=value...` adds evidence."
        )
    } else {
        format!("Add evidence with `epistem stem add {id} <provenance> name=value...`.")
    };
    writeln!(out, "{listed}\n{next}").map_err(Error::Output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provenance::testing::required_fields;
    use crate::record::{self, Value};

    #[test]
    fn a_code_span_is_one_word_with_its_spacing() {
        assert_eq!(
            words("Run  `git  diff   --stat`  twice,  then `ls`."),
            ["Run", "`git  diff   --stat`", "twice,", "then", "`ls`."]
        );
        // A span that is never closed takes the rest of the line.
        assert_eq!(words("see `a  b  "), ["see", "`a  b"]);
        assert_eq!(words("   "), Vec::<String>::new());
    }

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
    fn a_paragraph_given_as_one_line_is_wrapped_at_the_body_width() {
        let given = "The upload worker retries a failed part three times with a delay that doubles from one second, and it gives up on the whole upload when one part has failed four times in a row.";
        let written = wrapped(given);
        assert_eq!(
            written,
            "The upload worker retries a failed part three times with a delay that doubles from one\n\
             second, and it gives up on the whole upload when one part has failed four times in a\n\
             row."
        );
        assert!(
            written
                .lines()
                .all(|line| line.chars().count() <= BODY_WIDTH)
        );
        assert_eq!(wrapped("  Short.\n"), "Short.");

        // A word that cannot be broken gets a line of its own.
        let url = format!("https://example.com/{}", "a".repeat(BODY_WIDTH));
        assert_eq!(
            wrapped(&format!("See {url} for it.")),
            format!("See\n{url}\nfor it.")
        );
        // A code span is not broken, so a line ends early before one that does not fit.
        let filler = "x".repeat(70);
        assert_eq!(
            wrapped(&format!("{filler} sets `annex-ignore = true` there `x`.")),
            format!("{filler} sets\n`annex-ignore = true` there `x`.")
        );
        // The width counts characters, and these are two bytes each.
        let word = "\u{e9}".repeat(43);
        assert_eq!(
            wrapped(&format!("{word} {word} {word}")),
            format!("{word} {word}\n{word}")
        );
    }

    #[test]
    fn a_wrapped_line_does_not_start_with_a_markdown_block_marker() {
        // Without the marker rule, each of these would be the first word of line 2.
        let filler = "x".repeat(BODY_WIDTH - 2);
        for marker in [
            "-", "+", "*", "#", "##", ">", "1.", "12)", "---", "===", "~~~", "<div>",
        ] {
            let written = wrapped(&format!("{filler} a {marker} b"));
            assert_eq!(written, format!("{filler} a {marker}\nb"), "{marker}");
        }
        // A fence mark opens a code span as well, which keeps what follows with it.
        let fence = format!("{filler} a ```sh b");
        assert_eq!(wrapped(&fence), fence);
        for word in ["-x", "1.5", "a.", "*bold*", "#1"] {
            let written = wrapped(&format!("{filler} a {word} b"));
            assert_eq!(written, format!("{filler} a\n{word} b"), "{word}");
        }
    }

    #[test]
    fn lines_that_the_writer_broke_are_kept() {
        let long = "word ".repeat(30);
        let long = long.trim();
        let list = format!("The steps:\n- {long}\n- two");
        assert_eq!(wrapped(&list), list);
        let fenced = format!("{long}\n\n```\n{long}\n```");
        assert_eq!(wrapped(&fenced), fenced);
        let indented = format!("Run:\n\n    {long}");
        assert_eq!(wrapped(&indented), indented);
        // A paragraph of one line is wrapped where another paragraph follows it.
        let two = wrapped(&format!("{long}\n\n{long}"));
        let paragraphs: Vec<&str> = two.split("\n\n").collect();
        assert_eq!(paragraphs.len(), 2, "{two}");
        for paragraph in paragraphs {
            assert_eq!(paragraph.lines().count(), 2, "{paragraph}");
            assert_eq!(paragraph.replace('\n', " "), long);
        }
        assert!(two.lines().all(|line| line.chars().count() <= BODY_WIDTH));
    }

    #[test]
    fn the_optional_assessed_date_is_left_to_the_writer() {
        let text = template(&draft(&[Provenance::Command]), TODAY);
        assert!(!text.contains("assessed"), "{text}");
    }

    #[test]
    fn every_provenance_gets_its_required_fields_and_no_others() {
        for &provenance in Provenance::all() {
            let text = template(&draft(&[provenance]), TODAY);
            let parsed = record::parse(&text, "r").unwrap();
            for issue in &parsed.issues {
                let unfilled = issue.message.contains("is empty")
                    || issue.message.contains("must be an integer");
                assert!(unfilled, "{provenance}: {}", issue.message);
            }
            assert_eq!(parsed.record.stems[0].provenance, Some(provenance));
            let mut expected = required_fields(provenance).to_vec();
            if provenance == Provenance::Source {
                // Of the three ways to say what the file holds, a draft offers the quote.
                expected.push("quote");
            }
            // The names as the file has them: a parsed stem leaves out an empty field.
            let written: Vec<&str> = text
                .lines()
                .skip_while(|line| *line != "[[stem]]")
                .skip(2)
                .take_while(|line| *line != FENCE)
                .filter(|line| !line.starts_with('#'))
                .filter_map(|line| line.split_once(" = "))
                .map(|(name, _)| name)
                .collect();
            assert_eq!(written, expected, "{provenance}");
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
