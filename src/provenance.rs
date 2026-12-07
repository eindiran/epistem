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

/// What a field is to a stem of one provenance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    /// The stem must carry the field.
    Required,
    /// The stem may carry the field in place of the required field `of`. `purpose` says
    /// what it is for, as the end of a message about a stem that has neither.
    InPlaceOf {
        of: &'static str,
        purpose: &'static str,
    },
    /// One of the ways a `source` stem says what the text it cites holds. The stem must
    /// carry at least one, and the parser reports a stem with none.
    Evidence,
}

const REQUIRED: Role = Role::Required;

impl Provenance {
    /// Every provenance. The list is the one clap derives, which leaves no variant out.
    pub(crate) fn all() -> &'static [Self] {
        <Self as clap::ValueEnum>::value_variants()
    }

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
        Self::all()
            .iter()
            .copied()
            .find(|provenance| provenance.name() == name)
    }

    /// The fields that make up a stem of this provenance, each with its role, in the
    /// order `epistem stem add` writes those it was given. Any other known field may be
    /// on the stem too, and is written after these.
    fn fields(self) -> &'static [(&'static str, Role)] {
        match self {
            Self::Message => &[
                ("who", REQUIRED),
                ("where", REQUIRED),
                ("quote", REQUIRED),
                ("observed", REQUIRED),
                ("expires", REQUIRED),
            ],
            Self::Post => &[
                ("url", REQUIRED),
                ("quote", REQUIRED),
                ("observed", REQUIRED),
                ("expires", REQUIRED),
            ],
            Self::Document => &[
                ("title", REQUIRED),
                ("revision", REQUIRED),
                ("locator", REQUIRED),
                ("quote", REQUIRED),
                (
                    "reading",
                    Role::InPlaceOf {
                        of: "quote",
                        purpose: "for what was read from a figure",
                    },
                ),
                ("observed", REQUIRED),
            ],
            Self::Source => &[
                ("path", REQUIRED),
                (
                    "rev",
                    Role::InPlaceOf {
                        of: "path",
                        purpose: "for a quote of a commit's message",
                    },
                ),
                ("quote", Role::Evidence),
                ("absent", Role::Evidence),
                ("sha256", Role::Evidence),
            ],
            Self::Command => &[
                ("run", REQUIRED),
                ("output", REQUIRED),
                ("observed", REQUIRED),
                ("expires", REQUIRED),
            ],
            Self::Measurement => &[
                ("instrument", REQUIRED),
                ("method", REQUIRED),
                ("value", REQUIRED),
                ("uncertainty", REQUIRED),
                ("samples", REQUIRED),
                ("by", REQUIRED),
                ("observed", REQUIRED),
            ],
            Self::Record => &[("id", REQUIRED)],
        }
    }

    /// The fields a stem of this provenance must carry, unless [`Self::in_place_of`]
    /// names a field that stands in for one.
    pub(crate) fn required(self) -> impl Iterator<Item = &'static str> {
        self.fields()
            .iter()
            .filter(|(_, role)| *role == Role::Required)
            .map(|(name, _)| *name)
    }

    /// The field that a stem of this provenance may carry in place of the required field
    /// `field`, and what it is for, as the end of a message about a stem with neither.
    pub(crate) fn in_place_of(self, field: &str) -> Option<(&'static str, &'static str)> {
        self.fields().iter().find_map(|(name, role)| match role {
            Role::InPlaceOf { of, purpose } if *of == field => Some((*name, *purpose)),
            _ => None,
        })
    }

    /// The fields of which a stem of this provenance must carry at least one. Only a
    /// `source` stem has any.
    pub(crate) fn evidence(self) -> impl Iterator<Item = &'static str> {
        self.fields()
            .iter()
            .filter(|(_, role)| *role == Role::Evidence)
            .map(|(name, _)| *name)
    }

    /// The fields of a new stem in the order `epistem stem add` writes those it was given.
    /// Fields that are not listed follow in the order of their names.
    pub(crate) fn written_first(self) -> impl Iterator<Item = &'static str> {
        self.fields().iter().map(|(name, _)| *name)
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
        for provenance in Provenance::all() {
            for (field, _) in provenance.fields() {
                assert!(field_kind(field).is_some(), "{provenance}: {field}");
            }
        }
    }

    #[test]
    fn a_field_stands_in_for_a_required_field_of_its_provenance() {
        for provenance in Provenance::all() {
            for (field, role) in provenance.fields() {
                if let Role::InPlaceOf { of, .. } = role {
                    assert!(
                        provenance.required().any(|required| required == *of),
                        "{provenance}: {field} for {of}"
                    );
                }
            }
        }
        assert_eq!(
            Provenance::Source.in_place_of("path"),
            Some(("rev", "for a quote of a commit's message"))
        );
        assert_eq!(Provenance::Source.in_place_of("quote"), None);
        assert_eq!(Provenance::Command.in_place_of("run"), None);
    }

    #[test]
    fn only_a_source_stem_has_a_choice_of_evidence() {
        for provenance in Provenance::all() {
            let evidence: Vec<&str> = provenance.evidence().collect();
            if *provenance == Provenance::Source {
                assert_eq!(evidence, ["quote", "absent", "sha256"]);
            } else {
                assert_eq!(evidence, Vec::<&str>::new(), "{provenance}");
            }
        }
    }

    #[test]
    fn every_provenance_that_clap_knows_has_a_name_that_reads_back() {
        assert_eq!(Provenance::all().len(), 7);
        for provenance in Provenance::all() {
            assert_eq!(Provenance::from_name(provenance.name()), Some(*provenance));
        }
        assert_eq!(Provenance::from_name("Source"), None);
    }
}
