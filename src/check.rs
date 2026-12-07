//! `epistem check`: lints the store. It reads the store as the work tree or the index
//! has it and runs the checks in order. Each check is a function from the loaded records
//! to findings, in the module of what it checks. The checks are listed under "Checks" in
//! `documentation/checks.md`.

use std::collections::BTreeSet;

use jiff::civil::Date;

use crate::artifact;
use crate::confidence;
use crate::config;
use crate::content;
use crate::docs::{self, Exempt};
use crate::error::Error;
use crate::finding::{Check, Finding};
use crate::git;
use crate::index;
use crate::layout::{ARTIFACTS_DIR, STORE_DIR};
use crate::pointers;
use crate::provenance::Provenance;
use crate::staged::Snapshot;
use crate::state::Cited;
use crate::store::{self, RecordFile, Store, id_order};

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
    // Where the records, the block, and cited files are read: the work tree, or the
    // copy of the index. git and git-annex are always asked about the repository itself.
    let tree = snapshot.as_ref().map_or(repo, Snapshot::store);
    let agents = index::read_agents(tree)?;
    if !tree.dir().is_dir() && index::current(&agents) == Ok(None) {
        return Ok(if staged && repo.dir().is_dir() {
            Outcome::NothingStaged
        } else {
            Outcome::NoStore
        });
    }
    let mut files = tree.load()?;
    // The config the commit holds, for a staged run.
    let settings = config::load(tree)?;
    let mut findings = Vec::new();
    if let Some(snapshot) = &snapshot {
        findings.extend(misnamed(snapshot, &mut files));
        // A stem pinned to a commit is read from that commit and not from the index.
        let cited: Vec<&str> = content::stems(&files)
            .filter(|(_, _, stem)| stem.provenance == Some(Provenance::Source))
            .filter_map(|(_, _, stem)| match Cited::of(stem)? {
                Cited::File(path) => Some(path),
                Cited::FileAt { .. } | Cited::Message(_) => None,
            })
            .collect();
        snapshot.add(&cited)?;
    }
    let reading = content::Reading {
        root: tree.root(),
        repo: repo.root(),
        staged,
        hints: true,
    };
    let artifacts_dir = format!("{STORE_DIR}/{ARTIFACTS_DIR}");
    let tracked = git::tracked(repo.root(), &[&artifacts_dir])?;
    let ids: BTreeSet<&str> = files.iter().map(|file| file.file_id.as_str()).collect();
    findings.extend(content::check(&reading, &files, &ids, today)?);
    findings.extend(misplaced(tree)?);
    if let Some(block) = index::expected(&files) {
        findings.extend(if staged {
            index::check_staged_block(&block, &files, &agents, repo)?
        } else {
            index::check_block(&block, &agents)
        });
        findings.extend(index::check_size(&block, settings.max_index_lines));
    }
    findings.extend(temporary_files(repo, staged)?);
    findings.extend(artifact::check(repo.root(), &tracked, &files)?);
    let base = base_commit(repo, base)?;
    findings.extend(confidence::check(repo.root(), &files, base, staged)?);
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

/// The revision that a check compares the repository with when the command names none.
const DEFAULT_BASE: &str = "HEAD";

/// The commit that the confidence check and the doc check compare with: `base`, or
/// `HEAD` when the command names none. `None` in a repository with no commit. Fails for
/// a `base` that names no commit.
fn base_commit<'a>(repo: &Store, base: Option<&'a str>) -> Result<Option<&'a str>, Error> {
    let rev = base.unwrap_or(DEFAULT_BASE);
    if git::is_commit(repo.root(), rev)? {
        Ok(Some(rev))
    } else if base.is_some() {
        Err(Error::Invalid(format!("`{rev}` does not name a commit")))
    } else {
        Ok(None)
    }
}

/// The line limits of the docs that git tracks outside the store and the paths in
/// `skip`, read from `snapshot` for a staged run and from the work tree otherwise. A doc
/// is compared with the commit `base`, and is new in a repository with no commit.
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

/// Markdown files in a subdirectory of the store, which are not loaded as records.
fn misplaced(store: &Store) -> Result<Vec<Finding>, Error> {
    Ok(store.misplaced()?.into_iter().map(misplaced_file).collect())
}

fn misplaced_file(path: String) -> Finding {
    Finding::error(
        Check::RecordLocation,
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
                    Check::TemporaryFile,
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
            Finding::error(Check::TemporaryFile, path, message)
        })
        .collect())
}
