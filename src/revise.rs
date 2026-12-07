//! `epistem revise`: changes the topic, the recheck, the claim, or the reason of a record
//! that exists. The claim is every paragraph of the body but the last, and the reason is
//! the last one, which is how `epistem new` writes them.

use std::io::Write;

use jiff::civil::Date;

use crate::edit::Change;
use crate::error::Error;
use crate::git;
use crate::index;
use crate::layout::AGENTS_FILE;
use crate::new::wrapped;
use crate::stem;
use crate::store::{self, Store, record_rel_path};

/// What to change in the record `id`. A field that is `None` stays as it is.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Revision<'a> {
    pub(crate) id: &'a str,
    pub(crate) topic: Option<&'a str>,
    pub(crate) recheck: Option<&'a str>,
    pub(crate) claim: Option<&'a str>,
    pub(crate) reason: Option<&'a str>,
}

/// The claim and the reason in `body`: the paragraphs before the last one, and the last
/// one. A body of one paragraph is a claim with no reason.
fn parts(body: &str) -> (&str, Option<&str>) {
    let mut last_gap = None;
    let mut offset = 0;
    for line in body.split_inclusive('\n') {
        if line.trim().is_empty() {
            last_gap = Some((offset, offset + line.len()));
        }
        offset += line.len();
    }
    match last_gap {
        Some((start, end)) => (body[..start].trim_end(), Some(&body[end..])),
        None => (body, None),
    }
}

/// The body that `revision` asks for, given the one the record has now.
fn revised_body(body: &str, revision: &Revision) -> Result<String, Error> {
    let fenced = |line: &str| {
        let line = line.trim_start();
        line.starts_with("```") || line.starts_with("~~~")
    };
    let (claim, reason) = match (revision.claim, revision.reason) {
        (Some(claim), Some(reason)) => (wrapped(claim), Some(wrapped(reason))),
        // A blank line in a code block does not end a paragraph.
        _ if body.lines().any(fenced) => {
            return Err(Error::Invalid(
                "the body has a code block, so its claim and reason cannot be told apart: give both `--claim` and `--reason`"
                    .to_owned(),
            ));
        }
        (claim, reason) => {
            let (old_claim, old_reason) = parts(body);
            (
                claim.map_or_else(|| old_claim.to_owned(), wrapped),
                reason
                    .map(wrapped)
                    .or_else(|| old_reason.map(str::to_owned)),
            )
        }
    };
    Ok([Some(claim), reason]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n\n"))
}

/// A list of `names` in a sentence: `the topic`, `the topic and the claim`, or
/// `the topic, the claim, and the reason`.
fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => format!("the {one}"),
        [one, other] => format!("the {one} and the {other}"),
        [first @ .., last] => {
            let first: Vec<String> = first.iter().map(|name| format!("the {name}")).collect();
            format!("{}, and the {last}", first.join(", "))
        }
    }
}

/// Nothing is written when the record would then fail `epistem check` in a way it does
/// not fail now. The error lists the findings.
pub(crate) fn revise(
    store: &Store,
    revision: &Revision,
    today: Date,
    out: &mut dyn Write,
) -> Result<(), Error> {
    let Revision {
        id,
        topic,
        recheck,
        claim,
        reason,
    } = *revision;
    let given = [
        ("topic", topic),
        ("recheck", recheck),
        ("claim", claim),
        ("reason", reason),
    ];
    let names: Vec<&str> = given
        .iter()
        .filter_map(|(name, value)| value.map(|_| *name))
        .collect();
    if names.is_empty() {
        return Err(Error::Invalid(
            "nothing to change: give `--topic`, `--recheck`, `--claim`, or `--reason`".to_owned(),
        ));
    }
    if let Some((name, _)) = given
        .iter()
        .find(|(_, value)| value.is_some_and(|text| text.trim().is_empty()))
    {
        return Err(Error::Invalid(format!("`--{name}` is empty")));
    }
    if topic.is_some_and(|topic| topic.contains('\n')) {
        return Err(Error::Invalid("the topic has to be one line".to_owned()));
    }

    let _lock = store.lock()?;
    if topic.is_some() {
        // The block lists the topic, so it is written again with the record.
        store::require_writable(&store.agents_path())?;
    }
    let (text, before) = stem::load(store, id)?;
    let path = record_rel_path(id);
    let mut changes = Vec::new();
    if let Some(topic) = topic {
        changes.push(Change::record_text("topic", topic, "id"));
    }
    if let Some(recheck) = recheck {
        changes.push(Change::record_text("recheck", recheck, "confidence"));
    }
    // The body is taken apart and compared with lines that end in `\n`. A file with
    // Windows line endings gets them back when the body is written.
    let unix = |body: &str| body.replace("\r\n", "\n");
    let body = if claim.is_some() || reason.is_some() {
        let body = revised_body(&unix(&before.record.body), revision)?;
        changes.push(Change::Body(body.clone()));
        body
    } else {
        unix(&before.record.body)
    };
    stem::save(
        store,
        id,
        &text,
        &changes,
        |record| {
            topic.is_none_or(|topic| record.topic == topic)
                && recheck.is_none_or(|recheck| record.recheck == recheck)
                && unix(&record.body) == body.trim()
                && record.stems == before.record.stems
        },
        today,
        &format!("{path} was not changed"),
    )?;

    let mut say = |line: &str| writeln!(out, "{line}").map_err(Error::Output);
    say(&format!("changed {} of {path}", listed(&names)))?;
    if topic.is_some() {
        say(&match index::write(store) {
            Ok(_) => format!("wrote its line in {AGENTS_FILE}"),
            Err(err) => format!(
                "{AGENTS_FILE} was not updated ({}): run `epistem index` once that is fixed",
                err.chain()
            ),
        })?;
    }
    // A record that no commit holds yet got its confidence with the claim it has now.
    if claim.is_some()
        && before.record.confidence.is_some()
        && git::file_at(store.root(), "HEAD", &path)?.is_some()
    {
        say(&stem::judge_again(id))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn revision<'a>(claim: Option<&'a str>, reason: Option<&'a str>) -> Revision<'a> {
        Revision {
            id: "r",
            topic: None,
            recheck: None,
            claim,
            reason,
        }
    }

    #[test]
    fn the_reason_is_the_last_paragraph_of_a_body_with_several() {
        assert_eq!(parts("A claim."), ("A claim.", None));
        assert_eq!(
            parts("A claim.\n\nMedium: one run."),
            ("A claim.", Some("Medium: one run."))
        );
        assert_eq!(
            parts("A claim\nof two lines.\n\nIts second paragraph.\n \nLow: a remark."),
            (
                "A claim\nof two lines.\n\nIts second paragraph.",
                Some("Low: a remark.")
            )
        );
    }

    #[test]
    fn a_part_that_is_not_given_is_kept() {
        let body = "The old claim.\n\nLow: the old reason.";
        let revised = |claim, reason| revised_body(body, &revision(claim, reason)).unwrap();
        assert_eq!(
            revised(Some("The new claim."), None),
            "The new claim.\n\nLow: the old reason."
        );
        assert_eq!(
            revised(None, Some("High: run today.")),
            "The old claim.\n\nHigh: run today."
        );
        assert_eq!(
            revised(Some("The new claim."), Some("High: run today.")),
            "The new claim.\n\nHigh: run today."
        );
    }

    #[test]
    fn a_reason_is_added_to_a_body_that_is_only_a_claim() {
        assert_eq!(
            revised_body("Only a claim.", &revision(None, Some("Low: a remark."))).unwrap(),
            "Only a claim.\n\nLow: a remark."
        );
    }

    #[test]
    fn a_body_with_a_code_block_is_replaced_only_whole() {
        let body = "A claim:\n\n```text\none\n\ntwo\n```\n\nLow: a remark.";
        let refused = revised_body(body, &revision(Some("Another claim."), None)).unwrap_err();
        assert!(
            refused
                .chain()
                .contains("give both `--claim` and `--reason`"),
            "{refused:?}"
        );
        assert_eq!(
            revised_body(body, &revision(Some("Another claim."), Some("High: run.")),).unwrap(),
            "Another claim.\n\nHigh: run."
        );
    }

    #[test]
    fn the_changed_fields_are_named_in_a_sentence() {
        assert_eq!(listed(&["topic"]), "the topic");
        assert_eq!(listed(&["topic", "claim"]), "the topic and the claim");
        assert_eq!(
            listed(&["topic", "claim", "reason"]),
            "the topic, the claim, and the reason"
        );
    }
}
