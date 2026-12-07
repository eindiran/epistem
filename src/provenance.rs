//! The provenances a stem can have and the fields each one requires: the table under
//! "Stems" in `documentation/design.md`.

use std::fmt;

/// Where a stem came from. Each stem has exactly one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, clap::ValueEnum)]
pub(crate) enum Provenance {
    /// Slack, email, IRC, or something a person said in the session
    Message,
    /// A bug report, forum thread, or blog post found by search
    Post,
    /// Documentation, a spec, a datasheet, a drawing, a paper
    Document,
    /// A direct read of code or data in the repository, or of one of its commits
    Source,
    /// Output of a command, tool, or script
    Command,
    /// A measurement by an agent or a person
    Measurement,
    /// An inference from another record
    Record,
}

impl Provenance {
    pub(crate) const ALL: [Self; 7] = [
        Self::Message,
        Self::Post,
        Self::Document,
        Self::Source,
        Self::Command,
        Self::Measurement,
        Self::Record,
    ];

    /// The value of a stem's `provenance` field.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Message => "message",
            Self::Post => "post",
            Self::Document => "document",
            Self::Source => "source",
            Self::Command => "command",
            Self::Measurement => "measurement",
            Self::Record => "record",
        }
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|provenance| provenance.name() == name)
    }

    /// Fields a stem of this provenance must carry, unless [`Self::in_place_of`] names a
    /// field that stands in for one.
    ///
    /// A `source` stem also needs `quote`, `sha256`, or `absent`. That choice cannot be
    /// listed here and is enforced by the parser.
    pub(crate) fn required(self) -> &'static [&'static str] {
        match self {
            Self::Message => &["who", "where", "quote", "observed", "expires"],
            Self::Post => &["url", "quote", "observed", "expires"],
            Self::Document => &["title", "revision", "locator", "quote", "observed"],
            Self::Source => &["path"],
            Self::Command => &["run", "output", "observed", "expires"],
            Self::Measurement => &[
                "instrument",
                "method",
                "value",
                "uncertainty",
                "samples",
                "by",
                "observed",
            ],
            Self::Record => &["id"],
        }
    }

    /// The field that a stem of this provenance may carry in place of the required field
    /// `field`, and what it is for, as the end of a message about a stem with neither.
    pub(crate) fn in_place_of(self, field: &str) -> Option<(&'static str, &'static str)> {
        match (self, field) {
            (Self::Source, "path") => Some(("rev", "for a quote of a commit's message")),
            (Self::Document, "quote") => Some(("reading", "for what was read from a figure")),
            _ => None,
        }
    }

    /// The fields of a new stem in the order `epistem stem add` writes those it was given.
    /// Fields that are not listed follow in the order of their names.
    pub(crate) fn written_first(self) -> &'static [&'static str] {
        match self {
            Self::Source => &["path", "rev", "quote", "absent", "sha256"],
            Self::Document => &[
                "title", "revision", "locator", "quote", "reading", "observed",
            ],
            _ => self.required(),
        }
    }
}

impl fmt::Display for Provenance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Days from `observed` to the `expires` date that `epistem new` writes. 30 is the period
/// the eval used for command output. The writer can edit the date.
pub(crate) const DEFAULT_EXPIRY_DAYS: i32 = 30;

/// What a stem field holds, which decides how it is validated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldKind {
    /// A non-empty string
    Text,
    /// A date written as `YYYY-MM-DD`
    Date,
    /// An integer of at least 1
    Count,
    /// A SHA-256 digest as 64 hexadecimal characters
    Sha256,
    /// A full commit id: 40 hexadecimal characters, or 64 in a SHA-256 repository
    Commit,
    /// A path relative to the repository root that stays inside it
    RepoPath,
    /// A path relative to the store directory, under `.artifacts/`
    ArtifactPath,
}

/// The kind of a stem field, or `None` for a name no provenance uses.
///
/// Any known field may appear on any stem. A name outside this list is rejected, so a
/// misspelled optional field such as `expires` is reported and not ignored.
pub(crate) fn field_kind(name: &str) -> Option<FieldKind> {
    Some(match name {
        "observed" | "expires" => FieldKind::Date,
        "samples" => FieldKind::Count,
        "sha256" => FieldKind::Sha256,
        "rev" => FieldKind::Commit,
        "path" => FieldKind::RepoPath,
        "artifact" => FieldKind::ArtifactPath,
        "who" | "where" | "quote" | "absent" | "reading" | "url" | "title" | "revision"
        | "locator" | "run" | "output" | "instrument" | "method" | "value" | "uncertainty"
        | "by" | "id" | "key" => FieldKind::Text,
        _ => return None,
    })
}

#[cfg(test)]
pub(crate) mod testing {
    use super::Provenance;

    /// The fields the design requires of a stem: the table under "Stems" in
    /// `documentation/design.md`, written out a second time. A test that takes them from
    /// [`Provenance::required`] expects whatever that function returns, and passes with
    /// a field missing from it.
    pub(crate) fn required_fields(provenance: Provenance) -> &'static [&'static str] {
        match provenance {
            Provenance::Message => &["who", "where", "quote", "observed", "expires"],
            Provenance::Post => &["url", "quote", "observed", "expires"],
            Provenance::Document => &["title", "revision", "locator", "quote", "observed"],
            Provenance::Source => &["path"],
            Provenance::Command => &["run", "output", "observed", "expires"],
            Provenance::Measurement => &[
                "instrument",
                "method",
                "value",
                "uncertainty",
                "samples",
                "by",
                "observed",
            ],
            Provenance::Record => &["id"],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_field_a_provenance_names_has_a_kind() {
        for provenance in Provenance::ALL {
            for field in provenance.required() {
                assert!(field_kind(field).is_some(), "{provenance}: {field}");
                if let Some((stand_in, _)) = provenance.in_place_of(field) {
                    assert!(field_kind(stand_in).is_some(), "{provenance}: {stand_in}");
                }
            }
            for field in provenance.written_first() {
                assert!(field_kind(field).is_some(), "{provenance}: {field}");
            }
        }
    }

    #[test]
    fn the_writing_order_starts_with_every_required_field() {
        for provenance in Provenance::ALL {
            let first = provenance.written_first();
            for field in provenance.required() {
                assert!(first.contains(field), "{provenance}: {field}");
            }
        }
    }
}
