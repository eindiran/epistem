//! The checks of what the records hold and cite. They need no history, no `AGENTS.md`,
//! and no git-annex, so a command that is about to write a record runs them on what it
//! would write and refuses when that adds an error (`epistem/write-gate.md`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use jiff::civil::Date;

use crate::budget::{MAX_RECORD_BYTES, MAX_TOPIC_CHARS};
use crate::date;
use crate::error::Error;
use crate::finding::{Check, Finding, Severity};
use crate::git;
use crate::provenance::Provenance;
use crate::record::{Scope, Stem};
use crate::secrets;
use crate::spelling;
use crate::state::{self, Assessment, Cited, Missing};
use crate::store::RecordFile;

/// Where the checks of the records read the files that stems cite.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Reading<'a> {
    /// The directory that cited paths are read under: the repository root, or the copy
    /// of the index for a staged run.
    pub(crate) root: &'a Path,
    /// The repository root, where git is asked about a path.
    pub(crate) repo: &'a Path,
    /// Whether `root` holds the index and not the work tree.
    pub(crate) staged: bool,
    /// Whether a finding about a stale stem ends with the command that rechecks it.
    pub(crate) hints: bool,
}

/// The findings of the checks that read the records and the files they cite. They need
/// no history, no `AGENTS.md`, and no git-annex, so a command that is about to write a
/// record can run them on what it would write.
pub(crate) fn check(
    reading: &Reading,
    files: &[RecordFile],
    ids: &BTreeSet<&str>,
    today: Date,
) -> Result<Vec<Finding>, Error> {
    let mut findings = format(files);
    findings.extend(observations(files, today));
    findings.extend(assessments(files, today));
    findings.extend(uncommittable(reading.repo, files)?);
    findings.extend(sources(reading, files));
    findings.extend(premises(files, ids));
    findings.extend(expiry(files, today));
    findings.extend(document_copies(files));
    findings.extend(secret_scan(files));
    findings.extend(budget(files));
    Ok(findings)
}

/// The state of every record of `files`, in their order, as `epistem list` and
/// `epistem show` give it. A record is invalid when `epistem check` reports a
/// `record-format` or `stem-field` error in it, including the two that the file alone
/// does not show: a date that has not happened yet, and a cited file that no commit can
/// hold.
pub(crate) fn states(
    root: &Path,
    files: &[RecordFile],
    today: Date,
) -> Result<Vec<Assessment>, Error> {
    let mut findings = observations(files, today);
    findings.extend(assessments(files, today));
    findings.extend(uncommittable(root, files)?);
    let errors: Vec<Vec<String>> = files
        .iter()
        .map(|file| {
            let path = file.rel_path();
            findings
                .iter()
                .filter(|finding| finding.location == path)
                .filter(|finding| matches!(finding.check, Check::RecordFormat | Check::StemField))
                .map(|finding| finding.message.clone())
                .collect()
        })
        .collect();
    Ok(state::assess(root, files, &errors, today))
}

/// The errors that a record would have as `after` and does not have as `before`, which
/// is `None` for a record that is being created. A command that writes a record refuses
/// when this is not empty. An error that was there before is not the command's to refuse
/// over. `ids` are the records of the store, the written one among them, which a
/// `record` stem can name.
///
/// No check of a record reads another record, so the other records are not checked here.
pub(crate) fn introduced(
    root: &Path,
    ids: &BTreeSet<&str>,
    before: Option<&RecordFile>,
    after: &RecordFile,
    today: Date,
) -> Result<Vec<Finding>, Error> {
    let reading = Reading {
        root,
        repo: root,
        staged: false,
        // A stem that is not written yet has no number to refresh.
        hints: false,
    };
    let errors = |file: &RecordFile| -> Result<Vec<Finding>, Error> {
        Ok(check(&reading, std::slice::from_ref(file), ids, today)?
            .into_iter()
            // New evidence is newer than the judgment by its nature. The command that
            // records it says to judge the confidence again, which `assess` then dates.
            .filter(|finding| finding.check != Check::ConfidenceOutdated)
            .filter(|finding| finding.severity == Severity::Error)
            .collect())
    };
    let mut old: BTreeMap<String, usize> = BTreeMap::new();
    if let Some(before) = before {
        for finding in errors(before)? {
            *old.entry(without_positions(&finding)).or_default() += 1;
        }
    }
    Ok(errors(after)?
        .into_iter()
        .filter(|finding| match old.get_mut(&without_positions(finding)) {
            Some(count) if *count > 0 => {
                *count -= 1;
                false
            }
            _ => true,
        })
        .collect())
}

/// What a finding says, with each number in its message left out. A write moves those
/// numbers and the error stays the same one: the stems after a removed stem are numbered
/// again, a file over its limit changes size, a line of the body moves down.
fn without_positions(finding: &Finding) -> String {
    let mut text = format!("{}\0{}\0", finding.check, finding.location);
    let mut in_number = false;
    for character in finding.message.chars() {
        if !character.is_ascii_digit() {
            text.push(character);
        } else if !in_number {
            text.push('#');
        }
        in_number = character.is_ascii_digit();
    }
    text
}

/// The error for a write that was refused: what was not done, then the findings that
/// the write would have caused, as `epistem check` prints them.
pub(crate) fn refusal(what: &str, findings: &[Finding]) -> Error {
    let lines: Vec<String> = findings.iter().map(ToString::to_string).collect();
    Error::Invalid(format!("{what}:\n{}", lines.join("\n")))
}

/// Why no commit can hold the file at `path`, which is relative to the repository root,
/// under that name: it is inside the git directory, or git ignores it, or a symbolic
/// link on the way to it leaves the repository, or the file's name differs from `path`
/// in letter case. `None` for a file that can be committed, and for one that does not
/// exist.
pub(crate) fn uncommittable_reason(root: &Path, path: &str) -> Result<Option<String>, Error> {
    Ok(uncommittable_reasons(root, &[path])?.pop().flatten())
}

/// [`uncommittable_reason`] for each of `paths`, in their order. git is asked about all
/// of them at once.
fn uncommittable_reasons(root: &Path, paths: &[&str]) -> Result<Vec<Option<String>>, Error> {
    let mut reasons: Vec<Option<String>> = paths
        .iter()
        .map(|path| misnamed_reason(root, path))
        .collect();
    let ask: Vec<usize> = (0..paths.len())
        .filter(|index| reasons[*index].is_none())
        .collect();
    let asked: Vec<&str> = ask.iter().map(|index| paths[*index]).collect();
    for (index, ignored) in ask.into_iter().zip(git::ignored(root, &asked)?) {
        let path = paths[index];
        reasons[index] = match ignored {
            git::Ignored::No => None,
            git::Ignored::Yes => Some(format!(
                "`{path}` is ignored by git, so no commit can hold it"
            )),
            // A path inside a submodule: a commit of this repository holds the
            // submodule's commit and none of its files.
            git::Ignored::Refused(why) => Some(format!(
                "`{path}` cannot be in a commit of this repository: git says \"{why}\""
            )),
        };
    }
    Ok(reasons)
}

/// The reasons of [`uncommittable_reason`] that the file system shows, without git.
fn misnamed_reason(root: &Path, path: &str) -> Option<String> {
    if Path::new(path)
        .components()
        .next()
        .is_some_and(|first| first.as_os_str() == ".git")
    {
        return Some(format!("`{path}` is inside `.git/`, which no commit holds"));
    }
    if let (Ok(real_root), Ok(real)) = (root.canonicalize(), root.join(path).canonicalize())
        && !real.starts_with(&real_root)
    {
        return Some(format!(
            "`{path}` leads outside the repository through a symbolic link"
        ));
    }
    // git holds the file under its real name, and a file system that tells letter cases
    // apart does not open it under another.
    spelling::misspelled(root, path)
}

/// `source` stems that cite a file no commit can hold. See [`uncommittable_reason`]. A
/// stem pinned to a commit cites a file that the commit holds.
fn uncommittable(root: &Path, files: &[RecordFile]) -> Result<Vec<Finding>, Error> {
    let cited: Vec<(&RecordFile, String, &str)> = stems(files)
        .filter(|(_, _, stem)| stem.provenance == Some(Provenance::Source))
        .filter_map(|(file, label, stem)| match Cited::of(stem)? {
            Cited::File(path) => Some((file, label, path)),
            Cited::FileAt { .. } | Cited::Message(_) => None,
        })
        .collect();
    // Several stems can cite one file, which is asked about once.
    let paths: Vec<&str> = cited
        .iter()
        .map(|(_, _, path)| *path)
        .collect::<BTreeSet<&str>>()
        .into_iter()
        .collect();
    let reasons: BTreeMap<&str, Option<String>> = paths
        .iter()
        .copied()
        .zip(uncommittable_reasons(root, &paths)?)
        .collect();
    Ok(cited
        .into_iter()
        .filter_map(|(file, label, path)| {
            let reason = reasons.get(path)?.as_ref()?;
            Some(Finding::error(
                Check::StemField,
                file.rel_path(),
                format!("{label}: {reason}"),
            ))
        })
        .collect())
}

/// The stems of every readable record, with the record's file and each stem's number,
/// counted from 1.
fn numbered(files: &[RecordFile]) -> impl Iterator<Item = (&RecordFile, usize, &Stem)> {
    files.iter().flat_map(|file| {
        file.stems()
            .iter()
            .enumerate()
            .map(move |(index, stem)| (file, index + 1, stem))
    })
}

/// The stems of every readable record, with the record's file and each stem's label.
pub(crate) fn stems(files: &[RecordFile]) -> impl Iterator<Item = (&RecordFile, String, &Stem)> {
    numbered(files).map(|(file, number, stem)| (file, stem.label(number - 1), stem))
}

/// Malformed records and stems with missing or invalid fields.
fn format(files: &[RecordFile]) -> Vec<Finding> {
    let mut findings = Vec::new();
    for file in files {
        match &file.parsed {
            Err(message) => {
                findings.push(Finding::error(
                    Check::RecordFormat,
                    file.rel_path(),
                    message.clone(),
                ));
            }
            Ok(parsed) => findings.extend(parsed.issues.iter().map(|issue| {
                let check = match issue.scope {
                    Scope::Record => Check::RecordFormat,
                    Scope::Stem => Check::StemField,
                };
                Finding::error(check, file.rel_path(), issue.message.clone())
            })),
        }
    }
    findings
}

/// `source` stems that no longer match what they cite: the quote is gone, the hash
/// differs, or a text that the stem says is absent is there. A stem is a warning when
/// the clone lacks the commit it is pinned to or the content of the annexed file it
/// cites, since nothing can be compared.
fn sources(reading: &Reading, files: &[RecordFile]) -> Vec<Finding> {
    let mut findings = Vec::new();
    for (file, number, stem) in numbered(files) {
        if stem.provenance != Some(Provenance::Source) {
            continue;
        }
        let label = stem.label(number - 1);
        match Cited::of(stem) {
            // Reported by `uncommittable`. Whether a file opens under a name in another
            // letter case depends on the file system, and a file outside the repository
            // or inside `.git/` is not the repository's to read, so nothing is compared.
            Some(Cited::File(path)) if misnamed_reason(reading.repo, path).is_some() => {
                continue;
            }
            // A file that is in the work tree and was not staged is missing from the
            // commit. Quoting it again would change nothing: it has to be added.
            Some(Cited::File(path))
                if reading.staged
                    && fs::symlink_metadata(reading.root.join(path)).is_err()
                    && fs::symlink_metadata(reading.repo.join(path)).is_ok() =>
            {
                findings.push(Finding::error(
                    Check::SourceDrift,
                    file.rel_path(),
                    format!(
                        "{label}: `{path}` is in the work tree and not in the index: run `git add {path}`"
                    ),
                ));
                continue;
            }
            // A `path` that is present and invalid is left out of the stem, which then
            // reads as a quote of the message. The finding about the path is enough.
            Some(Cited::Message(_)) if has_stem_issues(file) => continue,
            _ => {}
        }
        let hint = if reading.hints {
            state::drift_hint(reading.root, &file.file_id, number, stem)
        } else {
            String::new()
        };
        let drift = match state::source_drift(reading.root, reading.repo, stem) {
            Ok(drift) => drift,
            Err(not_compared) => {
                let check = match not_compared.missing {
                    Missing::Commit => Check::CommitMissing,
                    Missing::Content => Check::ContentMissing,
                };
                findings.push(Finding::warning(
                    check,
                    file.rel_path(),
                    format!("{label}: {}", not_compared.message),
                ));
                continue;
            }
        };
        if drift.is_empty() {
            continue;
        }
        // The stem matches the file as it is in the work tree, so quoting it again would
        // change nothing: the commit lacks the file's changes.
        if let Some(path) = unstaged_match(reading, stem) {
            findings.push(Finding::error(
                Check::SourceDrift,
                file.rel_path(),
                format!(
                    "{label}: `{path}` matches the stem in the work tree and not in the index: run `git add {path}`"
                ),
            ));
            continue;
        }
        findings.extend(drift.into_iter().map(|drift| {
            Finding::error(
                Check::SourceDrift,
                file.rel_path(),
                format!("{label}: {drift}{hint}"),
            )
        }));
    }
    findings
}

/// The path that `stem` cites, when the run reads the index and the stem matches the
/// file in the work tree.
fn unstaged_match<'a>(reading: &Reading, stem: &'a Stem) -> Option<&'a str> {
    let Some(Cited::File(path)) = Cited::of(stem) else {
        return None;
    };
    (reading.staged
        && state::source_drift(reading.repo, reading.repo, stem)
            .is_ok_and(|drift| drift.is_empty()))
    .then_some(path)
}

fn has_stem_issues(file: &RecordFile) -> bool {
    file.parsed
        .as_ref()
        .is_ok_and(|parsed| parsed.issues.iter().any(|issue| issue.scope == Scope::Stem))
}

/// `record` stems that name a record that does not exist.
fn premises(files: &[RecordFile], ids: &BTreeSet<&str>) -> Vec<Finding> {
    stems(files)
        .filter_map(|(file, label, stem)| {
            let id = state::premise(stem)?;
            (!ids.contains(id)).then(|| {
                Finding::error(
                    Check::PremiseMissing,
                    file.rel_path(),
                    format!("{label}: record `{id}` does not exist"),
                )
            })
        })
        .collect()
}

fn expiry(files: &[RecordFile], today: Date) -> Vec<Finding> {
    numbered(files)
        .filter_map(|(file, number, stem)| {
            let expires = state::expired(stem, today)?;
            let label = stem.label(number - 1);
            let hint = state::refresh_hint(&file.file_id, number, stem);
            Some(Finding::warning(
                Check::StemExpired,
                file.rel_path(),
                format!("{label}: expired on {expires}{hint}"),
            ))
        })
        .collect()
}

/// `document` stems that cite a PDF by its URL and hold no copy of it. The URL can stop
/// answering, and the record is then left with a quote of a file nobody can open.
fn document_copies(files: &[RecordFile]) -> Vec<Finding> {
    numbered(files)
        .filter(|(_, _, stem)| {
            stem.provenance == Some(Provenance::Document)
                && stem.text("artifact").is_none()
                && stem.text("url").is_some_and(names_pdf)
        })
        .map(|(file, number, stem)| {
            Finding::warning(
                Check::DocumentCopy,
                file.rel_path(),
                format!(
                    "{}: cites a PDF by its URL and holds no copy of it: download the file and run `epistem artifact add <file> --record {} --stem {number}`",
                    stem.label(number - 1),
                    file.file_id
                ),
            )
        })
        .collect()
}

/// Whether the path of `url` ends in `.pdf`, before any query or fragment.
fn names_pdf(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    path.to_ascii_lowercase().ends_with(".pdf")
}

/// Days an `observed` or `assessed` date may be ahead of today. The writer's time zone
/// can be a day ahead of the one the check runs in.
const FUTURE_SLACK_DAYS: i32 = 1;

/// Records whose `assessed` date has not happened yet, and records with a stem observed
/// after the confidence was last judged. A record without the field has neither.
fn assessments(files: &[RecordFile], today: Date) -> Vec<Finding> {
    let latest = date::days_after(today, FUTURE_SLACK_DAYS).unwrap_or(today);
    let mut findings = Vec::new();
    for file in files {
        let Some(assessed) = file.record().and_then(|record| record.assessed) else {
            continue;
        };
        if assessed > latest {
            findings.push(Finding::error(
                Check::RecordFormat,
                file.rel_path(),
                format!("`assessed` is {assessed}, more than a day after today ({today})"),
            ));
        }
        // The newest evidence, and the first stem that holds it. A stem dated after
        // today is reported on its own and is no evidence of anything yet.
        let newest = file
            .stems()
            .iter()
            .enumerate()
            .filter_map(|(index, stem)| Some((date::parse(stem.text("observed")?)?, index)))
            .filter(|(observed, _)| *observed <= latest)
            .min_by_key(|(observed, index)| (std::cmp::Reverse(*observed), *index));
        if let Some((observed, index)) = newest
            && assessed < observed
        {
            let label = file.stems()[index].label(index);
            findings.push(Finding::error(
                Check::ConfidenceOutdated,
                file.rel_path(),
                format!(
                    "`assessed` is {assessed}, before {label} was observed on {observed}: judge `confidence` against the stems again, then run `epistem assess {}`",
                    file.file_id
                ),
            ));
        }
    }
    findings
}

/// Stems whose `observed` date has not happened yet.
fn observations(files: &[RecordFile], today: Date) -> Vec<Finding> {
    let latest = date::days_after(today, FUTURE_SLACK_DAYS).unwrap_or(today);
    stems(files)
        .filter_map(|(file, label, stem)| {
            let observed = stem.text("observed")?;
            (date::parse(observed)? > latest).then(|| {
                Finding::error(
                    Check::StemField,
                    file.rel_path(),
                    format!(
                        "{label}: `observed` is {observed}, more than a day after today ({today})"
                    ),
                )
            })
        })
        .collect()
}

fn secret_scan(files: &[RecordFile]) -> Vec<Finding> {
    files
        .iter()
        .flat_map(|file| {
            secrets::scan(&file.text).into_iter().map(|hit| {
                Finding::error(
                    Check::Secret,
                    file.rel_path(),
                    format!("line {} looks like a secret ({})", hit.line, hit.kind),
                )
            })
        })
        .collect()
}

fn budget(files: &[RecordFile]) -> Vec<Finding> {
    let mut findings = Vec::new();
    for file in files {
        if file.size_bytes > MAX_RECORD_BYTES {
            findings.push(Finding::error(
                Check::Budget,
                file.rel_path(),
                format!(
                    "the file is {} bytes, over the limit of {MAX_RECORD_BYTES}",
                    file.size_bytes
                ),
            ));
        }
        let Some(record) = file.record() else {
            continue;
        };
        let topic_chars = record.topic.chars().count();
        if topic_chars > MAX_TOPIC_CHARS {
            findings.push(Finding::error(
                Check::Budget,
                file.rel_path(),
                format!(
                    "`topic` is {topic_chars} characters, over the limit of {MAX_TOPIC_CHARS}: shorten it"
                ),
            ));
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finding::testing::summary;
    use crate::store::testing::{plain, record};

    const TODAY: Date = Date::constant(2026, 11, 14);

    #[test]
    fn a_write_introduces_an_error_that_the_record_did_not_have_wherever_its_numbers_moved() {
        let premise = |id: &str| format!("[[stem]]\nprovenance = \"record\"\nid = \"{id}\"\n");
        let ids: BTreeSet<&str> = ["base", "r"].into();
        let new_errors = |before: &str, after: &str| {
            let before = record("r", "t", before, "A claim.");
            let after = record("r", "t", after, "A claim.");
            summary(&introduced(Path::new("."), &ids, Some(&before), &after, TODAY).unwrap())
        };
        let missing =
            "epistem/r.md: error: stem 2 (record): record `gone` does not exist [premise-missing]";

        // The error moves from stem 1 to stem 2 and is the same error.
        let unchanged = new_errors(
            &premise("gone"),
            &format!("{}{}", premise("base"), premise("gone")),
        );
        assert_eq!(unchanged, Vec::<String>::new());
        // A second stem with the same fault is one error more.
        let twice = format!("{}{}", premise("gone"), premise("gone"));
        assert_eq!(new_errors(&premise("gone"), &twice), [missing]);
        // So is a fault of the same kind about something else.
        let other = format!("{}{}", premise("gone"), premise("lost"));
        assert_eq!(
            new_errors(&premise("gone"), &other),
            [missing.replace("gone", "lost")]
        );
        // A record that is being created has no errors to keep.
        let created = record("r", "t", &premise("gone"), "A claim.");
        assert_eq!(
            summary(&introduced(Path::new("."), &ids, None, &created, TODAY).unwrap()),
            [missing.replace("stem 2", "stem 1")]
        );
    }

    #[test]
    fn malformed_records_and_stem_fields_are_separate_checks() {
        let files = [
            RecordFile::from_bytes("broken".to_owned(), b"# no front matter\n"),
            record(
                "r",
                "",
                "[[stem]]\nprovenance = \"post\"\nurl = \"https://example.com/1\"\nquote = \"q\"\nobserved = \"2026-11-01\"\n",
                "A claim.",
            ),
        ];
        assert_eq!(
            summary(&format(&files)),
            [
                "epistem/broken.md: error: the file does not start with a `+++` front matter line [record-format]",
                "epistem/r.md: error: `topic` is empty [record-format]",
                "epistem/r.md: error: stem 1 (post): missing required field `expires` [stem-field]",
            ]
        );
    }

    #[test]
    fn a_source_quote_that_left_its_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("limits.py"), "MAX_BATCH = 50\n").unwrap();
        let stem = |quote: &str| {
            format!(
                "[[stem]]\nprovenance = \"source\"\npath = \"limits.py\"\nquote = \"{quote}\"\n"
            )
        };
        let files = [
            record("current", "t", &stem("MAX_BATCH = 50"), "A claim."),
            record("stale", "t", &stem("MAX_BATCH = 100"), "A claim."),
        ];
        let reading = Reading {
            root: dir.path(),
            repo: dir.path(),
            staged: false,
            hints: true,
        };
        assert_eq!(
            summary(&sources(&reading, &files)),
            [
                "epistem/stale.md: error: stem 1 (source): the quote is not in `limits.py`: quote the file again with `epistem stem refresh stale 1 lines=<n>-<m>` [source-drift]"
            ]
        );
    }

    #[test]
    fn a_text_that_a_stem_says_is_absent_is_an_error_once_it_is_in_the_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("app.py"), "import json\nimport   yaml\n").unwrap();
        let stem = |absent: &str| {
            format!("[[stem]]\nprovenance = \"source\"\npath = \"app.py\"\nabsent = \"{absent}\"\n")
        };
        let files = [
            record("holds", "t", &stem("import toml"), "A claim."),
            // Compared as a quote is, after collapsing each run of whitespace.
            record("present", "t", &stem("import yaml"), "A claim."),
            record(
                "gone",
                "t",
                &stem("x").replace("app.py", "removed.py"),
                "A claim.",
            ),
        ];
        let reading = Reading {
            root: dir.path(),
            repo: dir.path(),
            staged: false,
            hints: true,
        };
        assert_eq!(
            summary(&sources(&reading, &files)),
            [
                "epistem/present.md: error: stem 1 (source): the `absent` text is in `app.py`: read the claim again and correct the record [source-drift]",
                "epistem/gone.md: error: stem 1 (source): `removed.py` does not exist: read the claim again and correct the record [source-drift]",
            ]
        );
    }

    #[test]
    fn a_pdf_is_known_by_the_path_of_its_url() {
        for pdf in [
            "https://example.com/ds/part.pdf",
            "https://example.com/ds/PART.PDF",
            "https://example.com/ds/part.pdf?rev=3",
            "https://example.com/ds/part.pdf#page=12",
        ] {
            assert!(names_pdf(pdf), "{pdf}");
        }
        for page in [
            "https://example.com/ds/part",
            "https://example.com/ds/part.html?file=part.pdf",
            "https://example.com/pdf",
        ] {
            assert!(!names_pdf(page), "{page}");
        }
    }

    #[test]
    fn a_premise_that_does_not_exist_is_an_error() {
        let stem = |id: &str| format!("[[stem]]\nprovenance = \"record\"\nid = \"{id}\"\n");
        let files = [
            plain("base"),
            record("sound", "t", &stem("base"), "A claim."),
            record("dangling", "t", &stem("removed"), "A claim."),
        ];
        assert_eq!(
            summary(&premises(
                &files,
                &files.iter().map(|file| file.file_id.as_str()).collect()
            )),
            [
                "epistem/dangling.md: error: stem 1 (record): record `removed` does not exist [premise-missing]"
            ]
        );
    }

    #[test]
    fn an_expired_stem_is_a_warning() {
        let stem = |expires: &str| {
            format!("[[stem]]\nprovenance = \"record\"\nid = \"x\"\nexpires = \"{expires}\"\n")
        };
        let command = "[[stem]]\nprovenance = \"command\"\nrun = \"r\"\noutput = \"o\"\nobserved = \"2026-10-01\"\nexpires = \"2026-11-13\"\n";
        let files = [
            record("past", "t", &stem("2026-11-13"), "A claim."),
            record("future", "t", &stem("2026-12-01"), "A claim."),
            // A stem that a command can recheck says which one.
            record(
                "rerun",
                "t",
                &format!("{}{command}", stem("2026-12-01")),
                "A claim.",
            ),
        ];
        let findings = expiry(&files, TODAY);
        assert_eq!(
            summary(&findings),
            [
                "epistem/past.md: warning: stem 1 (record): expired on 2026-11-13 [stem-expired]",
                "epistem/rerun.md: warning: stem 2 (command): expired on 2026-11-13: run the command again and pipe its output to `epistem stem refresh rerun 2` [stem-expired]"
            ]
        );
    }

    #[test]
    fn an_observation_dated_after_today_is_an_error() {
        let stem = |observed: &str| {
            format!("[[stem]]\nprovenance = \"record\"\nid = \"x\"\nobserved = \"{observed}\"\n")
        };
        // One day of slack: the writer's time zone can be a day ahead of the checker's.
        let files = [
            record("a-today", "t", &stem("2026-11-14"), "A claim."),
            record("b-tomorrow", "t", &stem("2026-11-15"), "A claim."),
            record("c-later", "t", &stem("2026-11-16"), "A claim."),
        ];
        assert_eq!(
            summary(&observations(&files, TODAY)),
            [
                "epistem/c-later.md: error: stem 1 (record): `observed` is 2026-11-16, more than a day after today (2026-11-14) [stem-field]"
            ]
        );
    }

    /// A record assessed on `assessed`, with one `record` stem per date in `observed`.
    fn assessed_on(id: &str, assessed: &str, observed: &[&str]) -> RecordFile {
        let stems: Vec<String> = observed
            .iter()
            .map(|date| {
                format!("[[stem]]\nprovenance = \"record\"\nid = \"x\"\nobserved = \"{date}\"\n")
            })
            .collect();
        let text = record(id, "t", &stems.concat(), "A claim.")
            .text
            .replace("recheck = ", &format!("{assessed}\nrecheck = "));
        RecordFile::from_bytes(id.to_owned(), text.as_bytes())
    }

    #[test]
    fn an_assessment_older_than_the_evidence_is_an_error() {
        let files = [
            assessed_on("a-same-day", "assessed = \"2026-11-10\"", &["2026-11-10"]),
            assessed_on(
                "b-older",
                "assessed = \"2026-11-10\"",
                &["2026-11-01", "2026-11-12", "2026-11-12"],
            ),
            assessed_on("c-no-stems", "assessed = \"2026-11-10\"", &[]),
            // A stem dated after today is an error of its own.
            assessed_on(
                "c-future-stem",
                "assessed = \"2026-11-10\"",
                &["2027-01-01"],
            ),
            // The field is optional, and a record without it has nothing to compare.
            assessed_on("d-without", "", &["2026-11-12"]),
        ];
        assert_eq!(
            summary(&assessments(&files, TODAY)),
            [
                "epistem/b-older.md: error: `assessed` is 2026-11-10, before stem 2 (record) was observed on 2026-11-12: judge `confidence` against the stems again, then run `epistem assess b-older` [confidence-outdated]"
            ]
        );
    }

    #[test]
    fn an_assessment_dated_after_today_is_an_error() {
        // One day of slack, as for `observed`.
        let files = [
            assessed_on("a-tomorrow", "assessed = \"2026-11-15\"", &[]),
            assessed_on("b-later", "assessed = \"2026-11-16\"", &[]),
        ];
        assert_eq!(
            summary(&assessments(&files, TODAY)),
            [
                "epistem/b-later.md: error: `assessed` is 2026-11-16, more than a day after today (2026-11-14) [record-format]"
            ]
        );
    }

    #[test]
    fn a_secret_in_the_body_or_a_stem_is_an_error_that_does_not_echo_it() {
        let token = format!("ghp_{}", "a".repeat(36));
        let files = [record(
            "r",
            "t",
            "",
            &format!("The deploy token is {token}."),
        )];
        let findings = secret_scan(&files);
        assert_eq!(
            summary(&findings),
            ["epistem/r.md: error: line 8 looks like a secret (GitHub token) [secret]"]
        );
        assert!(!findings[0].message.contains(&token));
    }

    #[test]
    fn the_record_size_limit_is_enforced() {
        let header_bytes = plain("r").size_bytes - "A claim.".len();
        let fits = record(
            "r",
            "a topic",
            "",
            &"x".repeat(MAX_RECORD_BYTES - header_bytes),
        );
        assert_eq!(fits.size_bytes, MAX_RECORD_BYTES);
        assert_eq!(budget(&[fits]), []);
        let over = record(
            "r",
            "a topic",
            "",
            &"x".repeat(MAX_RECORD_BYTES - header_bytes + 1),
        );
        assert_eq!(
            summary(&budget(&[over])),
            ["epistem/r.md: error: the file is 4097 bytes, over the limit of 4096 [budget]"]
        );
    }

    #[test]
    fn the_topic_limit_counts_characters_of_the_topic_alone() {
        // The id is long enough that the whole index line is far over the topic limit,
        // and the characters are two bytes each, so a byte count would be over it too.
        let id = "a-record-whose-id-is-forty-characters-xx";
        assert_eq!(id.len(), 40);
        let fits = record(id, &"\u{e9}".repeat(MAX_TOPIC_CHARS), "", "A claim.");
        assert_eq!(budget(&[fits]), []);
        let over = record(id, &"\u{e9}".repeat(MAX_TOPIC_CHARS + 1), "", "A claim.");
        assert_eq!(
            summary(&budget(&[over])),
            [
                "epistem/a-record-whose-id-is-forty-characters-xx.md: error: `topic` is 81 characters, over the limit of 80: shorten it [budget]"
            ]
        );
    }

    #[test]
    fn the_number_of_records_is_not_limited() {
        let many: Vec<RecordFile> = (0..300).map(|n| plain(&format!("r{n}"))).collect();
        assert_eq!(budget(&many), []);
    }
}
