//! How `epistem check` reports its findings: as text or as JSON, and whether the run
//! fails.

use std::fmt::Write as _;

use serde::Serialize;

use crate::docs::{DOC_SIZE, Exempt};
use crate::finding::{Finding, Severity};

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Format {
    /// One line per finding, then a line with the counts
    Text,
    /// One JSON object with the findings and the counts
    Json,
}

#[derive(Debug, Serialize)]
pub(crate) struct Report<'a> {
    findings: &'a [Finding],
    errors: usize,
    warnings: usize,
    /// The files that a tag exempts from a check.
    exempt: &'a [Exempt],
}

fn counted(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

impl<'a> Report<'a> {
    pub(crate) fn new(findings: &'a [Finding], exempt: &'a [Exempt]) -> Self {
        let errors = findings
            .iter()
            .filter(|finding| finding.severity == Severity::Error)
            .count();
        Self {
            findings,
            errors,
            warnings: findings.len() - errors,
            exempt,
        }
    }

    /// Whether the run fails: on any error, and with `strict` on any warning as well.
    pub(crate) fn fails(&self, strict: bool) -> bool {
        self.errors > 0 || (strict && self.warnings > 0)
    }

    /// The report in `format`, ending with a newline.
    pub(crate) fn render(&self, format: Format) -> String {
        match format {
            Format::Text => {
                let mut lines: Vec<String> =
                    self.findings.iter().map(ToString::to_string).collect();
                let mut counts = format!(
                    "{}, {}",
                    counted(self.errors, "error"),
                    counted(self.warnings, "warning")
                );
                // Said in every run, so that an exemption is not forgotten.
                if !self.exempt.is_empty() {
                    // Writing to a String cannot fail.
                    let _ = write!(
                        counts,
                        ", {} exempt from {DOC_SIZE}",
                        counted(self.exempt.len(), "doc")
                    );
                }
                lines.push(counts);
                lines.join("\n") + "\n"
            }
            Format::Json => {
                // Serializing strings and integers cannot fail.
                let mut text = serde_json::to_string(self).unwrap_or_default();
                text.push('\n');
                text
            }
        }
    }
}

/// Whether a hook's input says that the agent is already continuing because a stop hook
/// held it. `input` is the JSON object an agent harness writes to a hook's standard
/// input. Anything else is taken as no.
pub(crate) fn stop_hook_active(input: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(input)
        .ok()
        .and_then(|value| value.get("stop_hook_active")?.as_bool())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finding::Check;

    fn findings() -> Vec<Finding> {
        vec![
            Finding::error(
                Check::Budget,
                "epistem/a.md",
                "the file is \"big\"".to_owned(),
            ),
            Finding::warning(
                Check::StemExpired,
                "epistem/b.md",
                "stem 1: expired".to_owned(),
            ),
        ]
    }

    #[test]
    fn counts_are_pluralized() {
        assert_eq!(counted(0, "error"), "0 errors");
        assert_eq!(counted(1, "warning"), "1 warning");
        assert_eq!(counted(2, "error"), "2 errors");
    }

    #[test]
    fn text_is_one_line_per_finding_and_then_the_counts() {
        let findings = findings();
        assert_eq!(
            Report::new(&findings, &[]).render(Format::Text),
            "epistem/a.md: error: the file is \"big\" [budget]\n\
             epistem/b.md: warning: stem 1: expired [stem-expired]\n\
             1 error, 1 warning\n"
        );
        assert_eq!(
            Report::new(&[], &[]).render(Format::Text),
            "0 errors, 0 warnings\n"
        );
    }

    #[test]
    fn json_is_one_object_with_the_findings_and_the_counts() {
        let findings = findings();
        assert_eq!(
            Report::new(&findings, &[]).render(Format::Json),
            "{\"findings\":[\
             {\"severity\":\"error\",\"check\":\"budget\",\"location\":\"epistem/a.md\",\"message\":\"the file is \\\"big\\\"\"},\
             {\"severity\":\"warning\",\"check\":\"stem-expired\",\"location\":\"epistem/b.md\",\"message\":\"stem 1: expired\"}\
             ],\"errors\":1,\"warnings\":1,\"exempt\":[]}\n"
        );
        assert_eq!(
            Report::new(&[], &[]).render(Format::Json),
            "{\"findings\":[],\"errors\":0,\"warnings\":0,\"exempt\":[]}\n"
        );
    }

    #[test]
    fn exempt_files_are_counted_in_the_text_and_listed_in_the_json() {
        let exempt = [Exempt {
            path: "docs/bring-up.md".to_owned(),
            check: Check::DocSize,
            lines: 494,
            reason: "one procedure".to_owned(),
        }];
        let report = Report::new(&[], &exempt);
        assert_eq!(
            report.render(Format::Text),
            "0 errors, 0 warnings, 1 doc exempt from doc-size\n"
        );
        assert_eq!(
            report.render(Format::Json),
            "{\"findings\":[],\"errors\":0,\"warnings\":0,\"exempt\":[\
             {\"path\":\"docs/bring-up.md\",\"check\":\"doc-size\",\"lines\":494,\"reason\":\"one procedure\"}]}\n"
        );
        // An exemption alone does not fail a run.
        assert!(!report.fails(true));
    }

    #[test]
    fn warnings_fail_only_a_strict_run() {
        let findings = findings();
        let warning_only = &findings[1..];
        assert!(Report::new(&findings, &[]).fails(false));
        assert!(!Report::new(warning_only, &[]).fails(false));
        assert!(Report::new(warning_only, &[]).fails(true));
        assert!(!Report::new(&[], &[]).fails(true));
    }

    #[test]
    fn only_a_true_stop_hook_active_field_counts() {
        assert!(stop_hook_active(
            "{\"hook_event_name\":\"Stop\",\"stop_hook_active\":true}"
        ));
        for input in [
            "{\"hook_event_name\":\"Stop\",\"stop_hook_active\":false}",
            "{\"hook_event_name\":\"PostToolUse\"}",
            "{\"stop_hook_active\":\"true\"}",
            "[true]",
            "not json",
            "",
        ] {
            assert!(!stop_hook_active(input), "{input}");
        }
    }
}
