//! What `epistem check` reports: a finding, its severity, and the names of the checks.

use std::fmt;

use serde::{Serialize, Serializer};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Severity {
    Error,
    Warning,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Error => "error",
            Self::Warning => "warning",
        })
    }
}

/// Declares [`Check`] from one list of variants and names, so that neither the names
/// nor the list of all checks can leave a variant out.
macro_rules! checks {
    ($($variant:ident => $name:literal,)*) => {
        /// A check of `epistem check`, in the order of the table in
        /// `documentation/checks.md`, which says what each one reports.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum Check {
            $($variant,)*
        }

        impl Check {
            /// Every check, for the test that compares the list with the docs.
            #[cfg(test)]
            pub(crate) const ALL: &[Self] = &[$(Self::$variant,)*];

            /// The stable name, printed in brackets after a finding.
            pub(crate) const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)*
                }
            }
        }
    };
}

checks! {
    RecordFormat => "record-format",
    RecordLocation => "record-location",
    StemField => "stem-field",
    SourceDrift => "source-drift",
    CommitMissing => "commit-missing",
    ContentMissing => "content-missing",
    PremiseMissing => "premise-missing",
    StemExpired => "stem-expired",
    DocumentCopy => "document-copy",
    ConfidenceUnchanged => "confidence-unchanged",
    ConfidenceOutdated => "confidence-outdated",
    IndexBlock => "index-block",
    Budget => "budget",
    Secret => "secret",
    TemporaryFile => "temporary-file",
    AnnexVersion => "annex-version",
    ArtifactKey => "artifact-key",
    ArtifactBlob => "artifact-blob",
    ArtifactCopies => "artifact-copies",
    ArtifactUncited => "artifact-uncited",
    DocSize => "doc-size",
    IgnoreTag => "ignore-tag",
    DanglingPointer => "dangling-pointer",
}

impl fmt::Display for Check {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl Serialize for Check {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Finding {
    pub(crate) severity: Severity,
    pub(crate) check: Check,
    /// The file or directory the finding is about, relative to the repository root.
    pub(crate) location: String,
    pub(crate) message: String,
}

impl Finding {
    pub(crate) fn error(check: Check, location: impl Into<String>, message: String) -> Self {
        Self {
            severity: Severity::Error,
            check,
            location: location.into(),
            message,
        }
    }

    pub(crate) fn warning(check: Check, location: impl Into<String>, message: String) -> Self {
        Self {
            severity: Severity::Warning,
            check,
            location: location.into(),
            message,
        }
    }
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {}: {} [{}]",
            self.location, self.severity, self.message, self.check
        )
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::Finding;

    /// Each finding as `epistem check` prints it.
    pub(crate) fn summary(findings: &[Finding]) -> Vec<String> {
        findings.iter().map(ToString::to_string).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_docs_list_every_check_in_the_order_of_the_code() {
        let listed: Vec<&str> = include_str!("../documentation/checks.md")
            .lines()
            .skip_while(|line| *line != "| Name | Reports | Result |")
            .skip(2)
            .take_while(|line| line.starts_with('|'))
            .filter_map(|row| Some(row.strip_prefix("| `")?.split_once('`')?.0))
            .collect();
        let named: Vec<&str> = Check::ALL.iter().map(|check| check.name()).collect();
        assert_eq!(listed, named);
    }

    #[test]
    fn a_finding_is_one_line_that_ends_with_the_name_of_its_check() {
        let finding = Finding::warning(
            Check::StemExpired,
            "epistem/batch-limit.md",
            "stem 1 (command): expired on 2026-11-01".to_owned(),
        );
        assert_eq!(
            finding.to_string(),
            "epistem/batch-limit.md: warning: stem 1 (command): expired on 2026-11-01 [stem-expired]"
        );
        assert_eq!(
            serde_json::to_string(&finding).unwrap(),
            r#"{"severity":"warning","check":"stem-expired","location":"epistem/batch-limit.md","message":"stem 1 (command): expired on 2026-11-01"}"#
        );
    }
}
