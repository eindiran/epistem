//! `epistem check`: lints the store. Each check is a function from the loaded records to
//! findings. The checks are listed under "Checks" in `documentation/checks.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::Path;

use jiff::civil::Date;
use serde::Serialize;

use crate::annex::{self, Availability};
use crate::budget::{MAX_RECORD_BYTES, MAX_TOPIC_CHARS};
use crate::config;
use crate::date;
use crate::docs::{self, Exempt};
use crate::error::Error;
use crate::git;
use crate::index;
use crate::pointers;
use crate::provenance::Provenance;
use crate::record::{self, Scope, Stem};
use crate::secrets;
use crate::spelling;
use crate::staged::Snapshot;
use crate::state::{self, Cited, Missing};
use crate::store::{
    self, AGENTS_FILE, ARTIFACTS_DIR, RecordFile, STORE_DIR, Store, id_order, record_rel_path,
};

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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Finding {
    pub(crate) severity: Severity,
    /// A stable name for the check, printed in brackets after the message.
    pub(crate) check: &'static str,
    /// The file or directory the finding is about, relative to the repository root.
    pub(crate) location: String,
    pub(crate) message: String,
}

impl Finding {
    pub(crate) fn error(check: &'static str, location: impl Into<String>, message: String) -> Self {
        Self {
            severity: Severity::Error,
            check,
            location: location.into(),
            message,
        }
    }

    pub(crate) fn warning(
        check: &'static str,
        location: impl Into<String>,
        message: String,
    ) -> Self {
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

// Check names.
pub(crate) const RECORD_FORMAT: &str = "record-format";
pub(crate) const RECORD_LOCATION: &str = "record-location";
pub(crate) const STEM_FIELD: &str = "stem-field";
pub(crate) const SOURCE_DRIFT: &str = "source-drift";
pub(crate) const COMMIT_MISSING: &str = "commit-missing";
pub(crate) const CONTENT_MISSING: &str = "content-missing";
pub(crate) const PREMISE_MISSING: &str = "premise-missing";
pub(crate) const STEM_EXPIRED: &str = "stem-expired";
pub(crate) const SECRET: &str = "secret";
pub(crate) const BUDGET: &str = "budget";
pub(crate) const INDEX_BLOCK: &str = "index-block";
pub(crate) const ANNEX_VERSION: &str = "annex-version";
pub(crate) const ARTIFACT_BLOB: &str = "artifact-blob";
pub(crate) const ARTIFACT_KEY: &str = "artifact-key";
pub(crate) const ARTIFACT_COPIES: &str = "artifact-copies";
pub(crate) const CONFIDENCE_UNCHANGED: &str = "confidence-unchanged";
pub(crate) const CONFIDENCE_OUTDATED: &str = "confidence-outdated";
pub(crate) const ARTIFACT_UNCITED: &str = "artifact-uncited";
pub(crate) const TEMPORARY_FILE: &str = "temporary-file";
pub(crate) const DOCUMENT_COPY: &str = "document-copy";

const DEFAULT_BASE: &str = "HEAD";

#[derive(Debug, Clone, Copy)]
pub(crate) struct Options<'a> {
    pub(crate) today: Date,
    /// The revision that the confidence check compares stems against. `None` means
    /// `HEAD`, and that check is skipped in a repository with no commits.
    pub(crate) base: Option<&'a str>,
    /// Read the records, `AGENTS.md`, and the files that `source` stems cite from the git
    /// index, which is what a commit records, and not from the work tree.
    pub(crate) staged: bool,
}

#[derive(Debug)]
pub(crate) enum Outcome {
    /// The repository has no store: no store directory and no epistem block in
    /// `AGENTS.md`. A hook that runs in every repository has nothing to report.
    NoStore,
    /// A staged run in a repository whose store is in the work tree and not in the
    /// index, so that a commit would hold none of it.
    NothingStaged,
    Checked(Checked),
}

/// What a run of the checks found.
#[derive(Debug)]
pub(crate) struct Checked {
    pub(crate) findings: Vec<Finding>,
    /// The files that a tag exempts from a check, which the report lists so that the
    /// exemptions stay in view.
    pub(crate) exempt: Vec<Exempt>,
}

pub(crate) fn run(repo: &Store, options: Options) -> Result<Outcome, Error> {
    let Options {
        today,
        base,
        staged,
    } = options;
    // A command that writes a record and then the block is not read halfway.
    let _lock = repo.lock_to_read();
    let snapshot = if staged {
        Some(Snapshot::of_store(repo)?)
    } else {
        None
    };
    // Where the records, the block, and cited files are read. git and git-annex are
    // always asked about the repository itself.
    let content = snapshot.as_ref().map_or(repo, Snapshot::store);
    let agents = index::read_agents(content)?;
    if !content.dir().is_dir() && index::current(&agents) == Ok(None) {
        return Ok(if staged && repo.dir().is_dir() {
            Outcome::NothingStaged
        } else {
            Outcome::NoStore
        });
    }
    let mut files = content.load()?;
    // The config the commit holds, for a staged run.
    let settings = config::load(content)?;
    let mut findings = Vec::new();
    if let Some(snapshot) = &snapshot {
        findings.extend(misnamed(snapshot, &mut files));
        // A stem pinned to a commit is read from that commit and not from the index.
        let cited: Vec<&str> = stems(&files)
            .filter(|(_, _, stem)| stem.provenance == Some(Provenance::Source))
            .filter_map(|(_, _, stem)| match Cited::of(stem)? {
                Cited::File(path) => Some(path),
                Cited::FileAt { .. } | Cited::Message(_) => None,
            })
            .collect();
        snapshot.add(&cited)?;
    }
    let reading = Reading {
        root: content.root(),
        repo: repo.root(),
        staged,
        hints: true,
    };
    let artifacts_dir = format!("{STORE_DIR}/{ARTIFACTS_DIR}");
    let tracked = git::tracked(repo.root(), &[&artifacts_dir])?;
    let ids: BTreeSet<&str> = files.iter().map(|file| file.file_id.as_str()).collect();
    findings.extend(content_findings(&reading, &files, &ids, today)?);
    findings.extend(misplaced(content)?);
    findings.extend(if staged {
        staged_index_block(&files, &agents, repo)?
    } else {
        index_block(&files, &agents)
    });
    findings.extend(index_size(&files, settings.max_index_lines));
    findings.extend(temporary_files(repo, staged)?);
    findings.extend(artifacts(repo.root(), &tracked, &files)?);
    findings.extend(confidence(repo.root(), &files, base, staged)?);
    let docs = doc_sizes(repo, snapshot.as_ref(), base, &settings.doc_skip)?;
    findings.extend(docs.findings);
    findings.extend(pointers::check(
        repo.root(),
        staged,
        &ids,
        &settings.pointer_skip,
    )?);
    // Stable, so one record's findings stay in the order the checks ran.
    findings.sort_by(|a, b| id_order(&a.location).cmp(id_order(&b.location)));
    Ok(Outcome::Checked(Checked {
        findings,
        exempt: docs.exempt,
    }))
}

/// The line limits of the docs that git tracks outside the store and the paths in
/// `skip`, read from `snapshot` for a staged run and from the work tree otherwise. A doc
/// is compared with `base`, by default `HEAD`, and is new in a repository with no commit.
fn doc_sizes(
    repo: &Store,
    snapshot: Option<&Snapshot>,
    base: Option<&str>,
    skip: &[String],
) -> Result<docs::Checked, Error> {
    let paths = docs::tracked(repo.root(), skip)?;
    let files = match snapshot {
        Some(snapshot) => {
            let staged: Vec<&str> = paths.iter().map(String::as_str).collect();
            snapshot.export(&staged)?;
            snapshot.store().root()
        }
        None => repo.root(),
    };
    let rev = base.unwrap_or(DEFAULT_BASE);
    let base = git::is_commit(repo.root(), rev)?.then_some(rev);
    docs::check(files, repo.root(), &paths, base, snapshot.is_some())
}

/// Adds the staged record files that the snapshot could not export, because their names
/// are not UTF-8, to `files`. Returns the findings for those in a subdirectory, which are
/// not records.
fn misnamed(snapshot: &Snapshot, files: &mut Vec<RecordFile>) -> Vec<Finding> {
    let mut findings = Vec::new();
    for path in snapshot.misnamed() {
        match store::record_id(path) {
            Some(id) => files.push(RecordFile::misnamed(id.to_owned())),
            None => findings.push(misplaced_file(path.clone())),
        }
    }
    files.sort_by(|a, b| a.file_id.cmp(&b.file_id));
    findings
}

/// Where the checks of the records read the files that stems cite.
#[derive(Debug, Clone, Copy)]
struct Reading<'a> {
    /// The directory that cited paths are read under: the repository root, or the copy
    /// of the index for a staged run.
    root: &'a Path,
    /// The repository root, where git is asked about a path.
    repo: &'a Path,
    /// Whether `root` holds the index and not the work tree.
    staged: bool,
    /// Whether a finding about a stale stem ends with the command that rechecks it.
    hints: bool,
}

/// The findings of the checks that read the records and the files they cite. They need
/// no history, no `AGENTS.md`, and no git-annex, so a command that is about to write a
/// record can run them on what it would write.
fn content_findings(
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
        Ok(
            content_findings(&reading, std::slice::from_ref(file), ids, today)?
                .into_iter()
                // New evidence is newer than the judgment by its nature. The command that
                // records it says to judge the confidence again, which `assess` then dates.
                .filter(|finding| finding.check != CONFIDENCE_OUTDATED)
                .filter(|finding| finding.severity == Severity::Error)
                .collect(),
        )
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
                STEM_FIELD,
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
fn stems(files: &[RecordFile]) -> impl Iterator<Item = (&RecordFile, String, &Stem)> {
    numbered(files).map(|(file, number, stem)| (file, stem.label(number - 1), stem))
}

/// Malformed records and stems with missing or invalid fields.
fn format(files: &[RecordFile]) -> Vec<Finding> {
    let mut findings = Vec::new();
    for file in files {
        match &file.parsed {
            Err(message) => {
                findings.push(Finding::error(
                    RECORD_FORMAT,
                    file.rel_path(),
                    message.clone(),
                ));
            }
            Ok(parsed) => findings.extend(parsed.issues.iter().map(|issue| {
                let check = match issue.scope {
                    Scope::Record => RECORD_FORMAT,
                    Scope::Stem => STEM_FIELD,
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
                    SOURCE_DRIFT,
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
                    Missing::Commit => COMMIT_MISSING,
                    Missing::Content => CONTENT_MISSING,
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
                SOURCE_DRIFT,
                file.rel_path(),
                format!(
                    "{label}: `{path}` matches the stem in the work tree and not in the index: run `git add {path}`"
                ),
            ));
            continue;
        }
        findings.extend(drift.into_iter().map(|drift| {
            Finding::error(
                SOURCE_DRIFT,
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
                    PREMISE_MISSING,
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
                STEM_EXPIRED,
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
                DOCUMENT_COPY,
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

/// Markdown files in a subdirectory of the store, which are not loaded as records.
fn misplaced(store: &Store) -> Result<Vec<Finding>, Error> {
    Ok(store.misplaced()?.into_iter().map(misplaced_file).collect())
}

fn misplaced_file(path: String) -> Finding {
    Finding::error(
        RECORD_LOCATION,
        path,
        format!("records must be directly in `{STORE_DIR}/`: move the file there or delete it"),
    )
}

/// A leftover temporary file is a warning in the work tree, since a command that is
/// running now has one for a moment. Staged, it would be part of the commit.
fn temporary_files(repo: &Store, staged: bool) -> Result<Vec<Finding>, Error> {
    if !staged {
        return Ok(repo
            .temporary_files()?
            .into_iter()
            .map(|path| {
                Finding::warning(
                    TEMPORARY_FILE,
                    path,
                    "a temporary file that an epistem command left behind: delete it".to_owned(),
                )
            })
            .collect());
    }
    let globs = [store::temporary_glob(""), store::temporary_glob(STORE_DIR)];
    let globs: Vec<&str> = globs.iter().map(String::as_str).collect();
    let mut paths: Vec<String> = git::tracked_matching(repo.root(), &globs, &[])?
        .into_iter()
        .map(|file| file.path)
        .collect();
    // A path whose merge is not resolved has an entry for each side.
    paths.dedup();
    Ok(paths
        .into_iter()
        .map(|path| {
            let message = format!(
                "a temporary file that an epistem command left behind is staged: take it out with `git rm --cached {path}` and delete it"
            );
            Finding::error(TEMPORARY_FILE, path, message)
        })
        .collect())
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
                RECORD_FORMAT,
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
                CONFIDENCE_OUTDATED,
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
                    STEM_FIELD,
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
                    SECRET,
                    file.rel_path(),
                    format!("line {} looks like a secret ({})", hit.line, hit.kind),
                )
            })
        })
        .collect()
}

/// The block that `epistem index` would write, when it has more lines than `max`. A
/// warning: the limit is not measured, and a long index does not make a record wrong.
fn index_size(files: &[RecordFile], max: usize) -> Vec<Finding> {
    // A record without a usable topic has a finding of its own, and no block can be
    // generated to count until it is fixed.
    let Ok(lines) = index::lines(files) else {
        return Vec::new();
    };
    let count = index::render(&lines).lines().count();
    if count <= max {
        return Vec::new();
    }
    vec![Finding::warning(
        BUDGET,
        AGENTS_FILE,
        format!(
            "the epistem block is {count} lines, over the limit of {max}: delete or merge records that are no longer needed, or set a higher `index_lines` under `[budget]` in `{STORE_DIR}/{}`",
            config::CONFIG_FILE
        ),
    )]
}

fn budget(files: &[RecordFile]) -> Vec<Finding> {
    let mut findings = Vec::new();
    for file in files {
        if file.size_bytes > MAX_RECORD_BYTES {
            findings.push(Finding::error(
                BUDGET,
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
                BUDGET,
                file.rel_path(),
                format!(
                    "`topic` is {topic_chars} characters, over the limit of {MAX_TOPIC_CHARS}: shorten it"
                ),
            ));
        }
    }
    findings
}

/// The block in `AGENTS.md` against what `epistem index` would write.
fn index_block(files: &[RecordFile], agents: &str) -> Vec<Finding> {
    // A record without a usable topic already has a finding, and no index can be
    // generated to compare against until it is fixed.
    let Ok(lines) = index::lines(files) else {
        return Vec::new();
    };
    let message = match index::is_current(agents, &index::render(&lines)) {
        Ok(true) => return Vec::new(),
        Ok(false) => match index::current(agents) {
            Ok(None) => match index::open_fence(agents) {
                Some(line) => format!(
                    "there is no epistem block outside the code fence that is opened on line {line} and never closed: close the fence, delete any block inside it, then run `epistem index`"
                ),
                None => "there is no epistem block: run `epistem index`".to_owned(),
            },
            _ => "the epistem block is out of date: run `epistem index`".to_owned(),
        },
        Err(message) => message,
    };
    vec![Finding::error(INDEX_BLOCK, AGENTS_FILE, message)]
}

/// [`index_block`] for a staged run, where `files` and `agents` are from the index and
/// `repo` is the work tree. The two can differ because one was staged without the other.
/// `epistem index` would then write the block that the work tree already has, so the
/// finding names the file to stage.
fn staged_index_block(
    files: &[RecordFile],
    agents: &str,
    repo: &Store,
) -> Result<Vec<Finding>, Error> {
    let found = index_block(files, agents);
    let (false, Ok(lines), Ok(staged_block)) = (
        found.is_empty(),
        index::lines(files),
        index::current(agents),
    ) else {
        return Ok(found);
    };
    let staged: BTreeSet<&str> = files.iter().map(|file| file.file_id.as_str()).collect();
    let not_staged: Vec<Finding> = staged_block
        .map_or_default(index::listed)
        .into_iter()
        // A record added with `git add --intent-to-add` is one of these: the index
        // names it and holds none of it.
        .filter(|id| !staged.contains(id) && repo.has_record(id))
        .map(|id| {
            let path = record_rel_path(id);
            let message = format!(
                "the staged block lists `{id}`, and `{path}` is not staged: run `git add {path}`"
            );
            Finding::error(INDEX_BLOCK, AGENTS_FILE, message)
        })
        .collect();
    if !not_staged.is_empty() {
        return Ok(not_staged);
    }
    if index::is_current(&index::read_agents(repo)?, &index::render(&lines)) != Ok(true) {
        return Ok(found);
    }
    // Through a symbolic link the block is in the file that the link names, and that
    // file is the one to stage.
    let holder =
        store::link_target(repo.root(), AGENTS_FILE).unwrap_or_else(|| AGENTS_FILE.to_owned());
    let message = match staged_block {
        Some(_) => format!(
            "the staged block does not match the staged records, and the block in the work tree does: run `git add {holder}`"
        ),
        None => format!(
            "the index has no epistem block in `{AGENTS_FILE}`, and the block in the work tree matches the staged records: run `git add {holder}`"
        ),
    };
    Ok(vec![Finding::error(INDEX_BLOCK, AGENTS_FILE, message)])
}

struct Citation<'a> {
    file: &'a RecordFile,
    label: String,
    /// The artifact's path relative to the repository root.
    path: String,
    key: &'a str,
}

fn citations(files: &[RecordFile]) -> Vec<Citation<'_>> {
    stems(files)
        .filter_map(|(file, label, stem)| {
            let path = format!("{STORE_DIR}/{}", stem.text("artifact")?);
            Some(Citation {
                file,
                label,
                path,
                key: stem.text("key")?,
            })
        })
        .collect()
}

/// The git-annex version, files under `.artifacts/` that are not annexed, cited keys
/// that do not match, and artifacts with no known copy.
fn artifacts(
    root: &Path,
    tracked: &[git::Tracked],
    files: &[RecordFile],
) -> Result<Vec<Finding>, Error> {
    let artifacts_dir = format!("{STORE_DIR}/{ARTIFACTS_DIR}");
    let cited = citations(files);
    // A store without artifacts is checked without git-annex, whichever version is
    // installed. A distribution's package can be older than the minimum, and that must
    // not fail the check of a store that never uses it.
    if tracked.is_empty() && cited.is_empty() {
        return Ok(Vec::new());
    }
    // An old git-annex is not run on the repository, so the artifact checks are skipped
    // along with it. The reader may be an agent in a hook, which should report this and
    // leave the machine's packages alone.
    let unusable = match annex::probe(root)? {
        Availability::Usable => None,
        Availability::TooOld(found) => Some(format!(
            "git-annex {found} is older than the minimum {}, so the artifacts cannot be checked. Upgrading it {NOT_FOR_AN_AGENT}",
            annex::MIN_VERSION
        )),
        Availability::Missing(reason) => Some(format!(
            "git-annex is not available ({reason}), so the artifacts cannot be checked. Installing it {NOT_FOR_AN_AGENT}"
        )),
    };
    if let Some(message) = unusable {
        return Ok(vec![Finding::error(ANNEX_VERSION, STORE_DIR, message)]);
    }

    let has_links = tracked.iter().any(|file| file.mode == git::SYMLINK_MODE);
    let located = if has_links {
        annex::whereis(root, &artifacts_dir)?
    } else {
        Vec::new()
    };
    let located: BTreeMap<&str, &annex::Located> = located
        .iter()
        .map(|file| (file.path.as_str(), file))
        .collect();

    let mut findings = Vec::new();
    for file in tracked {
        let message = if file.mode != git::SYMLINK_MODE {
            // An unlocked annexed file is staged as a small text file that names the
            // content. It is already in the annex and only has to be locked again.
            if git::staged_bytes(root, &file.path, annex::MAX_POINTER_BYTES)?
                .is_some_and(|staged| annex::is_pointer(&staged))
            {
                format!(
                    "an unlocked annexed file: lock it with `git annex lock {}`",
                    file.path
                )
            } else {
                "tracked as an ordinary file and not a locked annexed file: remove it from git and add it with `epistem artifact add`".to_owned()
            }
        } else if !located.contains_key(file.path.as_str()) {
            "a symbolic link that git-annex does not know: add artifacts with `epistem artifact add`"
                .to_owned()
        } else {
            continue;
        };
        findings.push(Finding::error(ARTIFACT_BLOB, &file.path, message));
    }
    for (path, file) in &located {
        if file.copies == 0 {
            findings.push(Finding::warning(
                ARTIFACT_COPIES,
                *path,
                "no repository is known to hold its content".to_owned(),
            ));
        }
    }
    // An artifact is added before a stem names it, so every artifact passes through
    // this state, and it is a warning.
    for path in located.keys() {
        if !cited.iter().any(|citation| citation.path == *path) {
            findings.push(Finding::warning(
                ARTIFACT_UNCITED,
                *path,
                format!(
                    "no stem cites it: write it into one with `epistem artifact add {path} --stem <n>`"
                ),
            ));
        }
    }
    let tracked_paths: BTreeSet<&str> = tracked.iter().map(|file| file.path.as_str()).collect();
    for Citation {
        file,
        label,
        path,
        key,
    } in &cited
    {
        let message = match located.get(path.as_str()) {
            Some(found) if found.key == *key => continue,
            Some(found) => {
                format!(
                    "{label}: cites key `{key}` but `{path}` has key `{}`",
                    found.key
                )
            }
            None if tracked_paths.contains(path.as_str()) => {
                format!("{label}: `{path}` is not an annexed file, so its key cannot match")
            }
            None => format!(
                "{label}: `{path}` is not in the store: add the file with `epistem artifact add`"
            ),
        };
        findings.push(Finding::error(ARTIFACT_KEY, file.rel_path(), message));
    }
    Ok(findings)
}

/// The end of a finding about a git-annex that cannot be used. Changing the machine's
/// packages is not something an agent should do to make a check pass.
const NOT_FOR_AN_AGENT: &str =
    "is for the person who runs this machine: tell them, and do not install packages yourself";

/// Whether two lists of stems hold different evidence. See [`state::evidence`].
fn stems_differ(before: &[Stem], after: &[Stem]) -> bool {
    state::evidence(before) != state::evidence(after)
}

/// Records whose `confidence` was not judged against the stems they have now.
///
/// A record with `judged` is held to it: the digest that `epistem assess` wrote has to
/// match the stems, whatever its dates and the record at `base` say. A date cannot show
/// which stems were judged, since a record can be judged and changed again within one
/// day (`epistem/judged-is-binding.md`). A record without `judged` is compared with
/// `base`: its stems differ while `confidence` and `assessed` are the same. Adding
/// `assessed` to a record that had none is a change.
fn confidence(
    root: &Path,
    files: &[RecordFile],
    base: Option<&str>,
    staged: bool,
) -> Result<Vec<Finding>, Error> {
    let rev = base.unwrap_or(DEFAULT_BASE);
    let has_base = git::is_commit(root, rev)?;
    if !has_base && base.is_some() {
        return Err(Error::Invalid(format!("`{rev}` does not name a commit")));
    }
    // A repository with no commits has nothing to compare against.
    let changed: BTreeSet<String> = if has_base {
        git::changed_since(root, rev, STORE_DIR, staged)?
            .into_iter()
            .collect()
    } else {
        BTreeSet::new()
    };
    let mut findings = Vec::new();
    for file in files {
        let path = file.rel_path();
        let Some(now) = file.record() else { continue };
        let Some(confidence) = now.confidence else {
            continue;
        };
        let again = format!(
            "judge the confidence against the stems again, then run `epistem assess {}`, with `--confidence <level>` when the value changes",
            file.file_id
        );
        if let Some(judged) = &now.judged {
            if *judged != state::evidence_digest(&now.stems) {
                findings.push(Finding::error(
                    CONFIDENCE_UNCHANGED,
                    path,
                    format!(
                        "its stems changed after `confidence` (`{confidence}`) was judged, since `judged` does not match them: {again}"
                    ),
                ));
            }
            continue;
        }
        if !changed.contains(&path) {
            continue;
        }
        let Some(before_text) = git::file_at(root, rev, &path)? else {
            continue;
        };
        let Ok(before) = record::parse(&before_text, &file.file_id) else {
            continue;
        };
        if before.record.confidence == Some(confidence)
            && before.record.assessed == now.assessed
            && stems_differ(&before.record.stems, &now.stems)
        {
            findings.push(Finding::error(
                CONFIDENCE_UNCHANGED,
                path,
                format!(
                    "its stems changed since {rev} while `confidence` (`{confidence}`) and `assessed` did not: {again}"
                ),
            ));
        }
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TODAY: Date = Date::constant(2026, 11, 14);

    fn record(id: &str, topic: &str, stems: &str, body: &str) -> RecordFile {
        let text = format!(
            "+++\nid = \"{id}\"\ntopic = \"{topic}\"\nconfidence = \"low\"\nrecheck = \"c\"\n{stems}+++\n\n{body}\n"
        );
        RecordFile::from_bytes(id.to_owned(), text.as_bytes())
    }

    fn plain(id: &str) -> RecordFile {
        record(id, "a topic", "", "A claim.")
    }

    fn summary(findings: &[Finding]) -> Vec<String> {
        findings.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn findings_print_location_severity_message_and_check() {
        let finding = Finding::warning(STEM_EXPIRED, "epistem/r.md", "stem 1: expired".to_owned());
        assert_eq!(
            finding.to_string(),
            "epistem/r.md: warning: stem 1: expired [stem-expired]"
        );
    }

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
    fn the_block_is_a_warning_past_its_line_limit_and_the_count_is_not_limited() {
        let many: Vec<RecordFile> = (0..300).map(|n| plain(&format!("r{n}"))).collect();
        assert_eq!(budget(&many), []);
        let lines = index::render(&index::lines(&many).unwrap()).lines().count();
        assert_eq!(index_size(&many, lines), []);
        let over = index_size(&many, lines - 1);
        assert_eq!(over.len(), 1);
        assert_eq!(over[0].severity, Severity::Warning);
        assert!(
            over[0].message.starts_with(&format!(
                "the epistem block is {lines} lines, over the limit of {}: ",
                lines - 1
            )),
            "{over:?}"
        );
        // No block can be generated while a record has no topic.
        let broken = [RecordFile::from_bytes(
            "broken".to_owned(),
            b"# no front matter\n",
        )];
        assert_eq!(index_size(&broken, 1), []);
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
    fn the_block_has_to_match_the_records() {
        let files = [plain("r")];
        let block = index::render(&index::lines(&files).unwrap());
        assert_eq!(index_block(&files, &format!("# Agents\n\n{block}\n")), []);

        let stale = index::render(&[]);
        assert_eq!(
            summary(&index_block(&files, &format!("{stale}\n"))),
            [
                "AGENTS.md: error: the epistem block is out of date: run `epistem index` [index-block]"
            ]
        );
        assert_eq!(
            summary(&index_block(&files, "# Agents\n")),
            ["AGENTS.md: error: there is no epistem block: run `epistem index` [index-block]"]
        );
        let unclosed = format!("{}\n", index::BEGIN);
        assert_eq!(
            summary(&index_block(&files, &unclosed)),
            [
                "AGENTS.md: error: AGENTS.md has `<!-- epistem:begin -->` without `<!-- epistem:end -->` [index-block]"
            ]
        );
    }

    #[test]
    fn the_block_is_not_compared_while_a_record_has_no_topic() {
        let files = [RecordFile::from_bytes(
            "broken".to_owned(),
            b"# no front matter\n",
        )];
        assert_eq!(index_block(&files, ""), []);
    }

    /// The text of the record `r` with one `command` stem that printed `output` on the
    /// day `observed`, and with `assessed` when a day is given.
    fn judged_text(output: &str, observed: &str, assessed: Option<&str>) -> String {
        let assessed = assessed.map_or_default(|day| format!("assessed = \"{day}\"\n"));
        format!(
            "+++\nid = \"r\"\ntopic = \"t\"\nconfidence = \"low\"\n{assessed}recheck = \"c\"\n\n[[stem]]\nprovenance = \"command\"\nrun = \"x\"\noutput = \"{output}\"\nobserved = \"{observed}\"\nexpires = \"2026-12-31\"\n+++\n\nA claim.\n"
        )
    }

    /// Commits everything in the repository of `store`.
    fn commit(store: &Store) {
        git::testing::git(store.root(), &["add", "--all"]);
        // Allowed to be empty: an assessment can leave the record as it was.
        git::testing::git(
            store.root(),
            &["commit", "--quiet", "--allow-empty", "--message", "store"],
        );
    }

    /// A repository whose one commit holds `text` as the record `r`.
    fn committed(text: &str) -> (tempfile::TempDir, Store) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        git::testing::git(&root, &["init", "--quiet"]);
        std::fs::create_dir(root.join(STORE_DIR)).unwrap();
        let store = Store::at(root);
        rewrite(&store, text);
        commit(&store);
        (temp, store)
    }

    fn read(store: &Store) -> String {
        std::fs::read_to_string(store.root().join("epistem/r.md")).unwrap()
    }

    /// Replaces the record `r` in the work tree.
    fn rewrite(store: &Store, text: &str) {
        std::fs::write(store.root().join("epistem/r.md"), text).unwrap();
    }

    /// Changes the output that the stem of the record `r` holds, and nothing else.
    fn change_output(store: &Store, from: &str, to: &str) {
        let old = format!("output = \"{from}\"");
        let text = read(store);
        assert!(text.contains(&old), "{text}");
        rewrite(store, &text.replace(&old, &format!("output = \"{to}\"")));
    }

    const NONE: [&str; 0] = [];

    /// Runs `epistem assess r` on the day `today`.
    fn assess_on(store: &Store, today: Date) {
        crate::assess::assess(store, "r", None, today, &mut Vec::new()).unwrap();
    }

    /// The check names of the findings of the confidence check against `HEAD`.
    fn unjudged(store: &Store) -> Vec<&'static str> {
        let files = store.load().unwrap();
        confidence(store.root(), &files, None, false)
            .unwrap()
            .iter()
            .map(|finding| finding.check)
            .collect()
    }

    #[test]
    fn stems_changed_and_assessed_again_on_the_same_day_pass() {
        // The commit holds a judgment dated today, written by hand.
        let (_temp, store) = committed(&judged_text("50", "2026-11-14", Some("2026-11-14")));
        change_output(&store, "50", "80");
        assert_eq!(unjudged(&store), [CONFIDENCE_UNCHANGED]);
        assess_on(&store, TODAY);
        assert_eq!(unjudged(&store), NONE);

        // The commit holds what `assess` wrote today, and the stems change after it.
        commit(&store);
        change_output(&store, "80", "90");
        assert_eq!(unjudged(&store), [CONFIDENCE_UNCHANGED]);
        assess_on(&store, TODAY);
        assert_eq!(unjudged(&store), NONE);
    }

    #[test]
    fn stems_changed_on_the_same_day_without_a_new_assessment_fail() {
        let (_temp, store) = committed(&judged_text("50", "2026-11-14", Some("2026-11-14")));
        // What `assess` wrote for the stems it judged says nothing about other stems.
        assess_on(&store, TODAY);
        change_output(&store, "50", "80");
        assert_eq!(unjudged(&store), [CONFIDENCE_UNCHANGED]);
        // The same after a commit, and after an assessment that a change follows.
        commit(&store);
        change_output(&store, "80", "90");
        assert_eq!(unjudged(&store), [CONFIDENCE_UNCHANGED]);
        assess_on(&store, TODAY);
        change_output(&store, "90", "95");
        assert_eq!(unjudged(&store), [CONFIDENCE_UNCHANGED]);
    }

    #[test]
    fn a_judgment_that_a_stem_change_follows_fails_whatever_the_commit_holds() {
        // The commit holds no judgment, or one of two weeks ago. After `assess` the date
        // differs from the commit's either way, so the date cannot show the change.
        for base in [None, Some("2026-11-01")] {
            let (_temp, store) = committed(&judged_text("50", "2026-11-01", base));
            assess_on(&store, TODAY);
            assert_eq!(unjudged(&store), NONE, "{base:?}");
            change_output(&store, "50", "80");
            assert_eq!(unjudged(&store), [CONFIDENCE_UNCHANGED], "{base:?}");
            assess_on(&store, TODAY);
            assert_eq!(unjudged(&store), NONE, "{base:?}");
        }
    }

    #[test]
    fn a_change_of_only_observed_and_expires_is_not_a_change_to_judge() {
        let (_temp, store) = committed(&judged_text("50", "2026-11-01", Some("2026-11-14")));
        let rechecked = judged_text("50", "2026-11-14", Some("2026-11-14"))
            .replace("expires = \"2026-12-31\"", "expires = \"2027-01-31\"");
        rewrite(&store, &rechecked);
        assert_eq!(unjudged(&store), NONE);
        // An assessment before the dates moved still stands after they did.
        rewrite(&store, &judged_text("50", "2026-11-01", Some("2026-11-14")));
        assess_on(&store, TODAY);
        commit(&store);
        let judged = read(&store);
        rewrite(
            &store,
            &judged.replace("observed = \"2026-11-01\"", "observed = \"2026-11-14\""),
        );
        assert_eq!(unjudged(&store), NONE);
    }

    #[test]
    fn a_judgment_on_another_day_passes_and_none_fails_as_before() {
        // The commit holds a judgment of two weeks ago, or none.
        for base in [Some("2026-11-01"), None] {
            let (_temp, store) = committed(&judged_text("50", "2026-11-01", base));
            rewrite(&store, &judged_text("80", "2026-11-01", base));
            assert_eq!(unjudged(&store), [CONFIDENCE_UNCHANGED], "{base:?}");
            // A later date, written by hand or by `assess`, is a judgment.
            rewrite(&store, &judged_text("80", "2026-11-01", Some("2026-11-14")));
            assert_eq!(unjudged(&store), NONE, "{base:?}");
            rewrite(&store, &judged_text("80", "2026-11-01", base));
            assess_on(&store, TODAY);
            assert_eq!(unjudged(&store), NONE, "{base:?}");
            // So is another confidence.
            let other = judged_text("80", "2026-11-01", base)
                .replace("confidence = \"low\"", "confidence = \"medium\"");
            rewrite(&store, &other);
            assert_eq!(unjudged(&store), NONE, "{base:?}");
        }
    }

    #[test]
    fn reordering_stems_is_not_a_change_and_editing_one_is() {
        let stems = |text: &str| {
            record("r", "t", text, "A claim.")
                .record()
                .unwrap()
                .stems
                .clone()
        };
        let a = "[[stem]]\nprovenance = \"record\"\nid = \"a\"\n";
        let b = "[[stem]]\nprovenance = \"record\"\nid = \"b\"\n";
        assert!(!stems_differ(
            &stems(&format!("{a}{b}")),
            &stems(&format!("{b}{a}"))
        ));
        assert!(stems_differ(&stems(a), &stems(b)));
        assert!(stems_differ(&stems(a), &stems(&format!("{a}{b}"))));
        assert!(stems_differ(&stems(a), &stems("")));
    }

    #[test]
    fn a_stem_that_only_moved_its_dates_holds_the_same_evidence() {
        let stems = |text: &str| {
            record("r", "t", text, "A claim.")
                .record()
                .unwrap()
                .stems
                .clone()
        };
        let command = |output: &str, observed: &str, expires: &str| {
            format!(
                "[[stem]]\nprovenance = \"command\"\nrun = \"r\"\noutput = \"{output}\"\nobserved = \"{observed}\"\nexpires = \"{expires}\"\n"
            )
        };
        let recorded = stems(&command("50", "2026-10-01", "2026-10-31"));
        let rechecked = stems(&command("50", "2026-11-14", "2026-12-14"));
        let changed = stems(&command("80", "2026-11-14", "2026-12-14"));
        assert!(!stems_differ(&recorded, &rechecked));
        assert!(stems_differ(&recorded, &changed));
    }

    #[test]
    fn the_docs_list_the_checks_that_the_code_names() {
        // A check name is a string constant that its module shares with the crate.
        let sources = [
            include_str!("check.rs"),
            include_str!("docs.rs"),
            include_str!("pointers.rs"),
        ];
        let mut named: Vec<&str> = sources
            .iter()
            .flat_map(|source| source.lines())
            .filter_map(|line| {
                let (_, value) = line
                    .strip_prefix("pub(crate) const ")?
                    .split_once(": &str = \"")?;
                value.strip_suffix("\";")
            })
            .collect();
        let mut listed: Vec<&str> = include_str!("../documentation/checks.md")
            .lines()
            .skip_while(|line| *line != "| Name | Reports | Result |")
            .skip(2)
            .take_while(|line| line.starts_with('|'))
            .filter_map(|row| Some(row.strip_prefix("| `")?.split_once('`')?.0))
            .collect();
        named.sort_unstable();
        listed.sort_unstable();
        assert_eq!(listed, named);
        assert!(named.contains(&SOURCE_DRIFT), "{named:?}");
    }
}
