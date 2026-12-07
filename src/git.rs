//! Runs `git` in a repository and reads the few things epistem needs from it.

use std::collections::BTreeSet;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::error::Error;

pub(crate) struct Output {
    pub(crate) success: bool,
    /// The exit code, or `None` when a signal ended git.
    pub(crate) code: Option<i32>,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

/// The command line as shown in error messages.
pub(crate) fn describe(args: &[&str]) -> String {
    format!("git {}", args.join(" "))
}

/// The variables that tie git to one repository and its index: what
/// `git rev-parse --local-env-vars` lists. A git hook gets them for the repository of its
/// commit (`epistem/git-hook-environment.md`), and a git command that inherits them acts
/// on that repository, whatever directory it is given.
const LOCAL_ENV: [&str; 15] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_CONFIG",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
    "GIT_OBJECT_DIRECTORY",
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_GRAFT_FILE",
    "GIT_INDEX_FILE",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_REPLACE_REF_BASE",
    "GIT_PREFIX",
    "GIT_SHALLOW_FILE",
    "GIT_COMMON_DIR",
];

/// Whether the git commands of this process run without the variables of [`LOCAL_ENV`].
static WITHOUT_LOCAL_ENV: AtomicBool = AtomicBool::new(false);

/// The git directory that git finds from `dir`, or from the current directory, when it
/// finds one.
fn git_dir(dir: Option<&Path>, with_local_env: bool) -> Result<Option<PathBuf>, Error> {
    let mut command = Command::new("git");
    if let Some(dir) = dir {
        command.arg("-C").arg(dir);
    }
    command.args(["rev-parse", "--absolute-git-dir"]);
    if !with_local_env {
        for name in LOCAL_ENV {
            command.env_remove(name);
        }
    }
    let output = command.stdin(Stdio::null()).output().map_err(not_started)?;
    let path = String::from_utf8_lossy(&output.stdout);
    let path = path.trim_end_matches(['\r', '\n']);
    Ok((output.status.success() && !path.is_empty()).then(|| PathBuf::from(path)))
}

/// Makes the git commands of this process work on the repository at `dir`, which the
/// user named with `--root`, when the variables of [`LOCAL_ENV`] lead to another one.
///
/// A hook that runs `epistem --root <dir>` on a second repository would otherwise read
/// the repository of the commit that ran the hook. In that repository itself the
/// variables are kept: its `GIT_INDEX_FILE` is the index of the commit being made.
pub(crate) fn work_on(dir: &Path) -> Result<(), Error> {
    if !LOCAL_ENV
        .iter()
        .any(|name| std::env::var_os(name).is_some())
    {
        return Ok(());
    }
    if let Some(named) = git_dir(None, true)?
        && git_dir(Some(dir), false)? != Some(named)
    {
        WITHOUT_LOCAL_ENV.store(true, Ordering::Relaxed);
    }
    Ok(())
}

fn command(dir: &Path, args: &[&str], variables: &[(&str, &str)]) -> Command {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(dir)
        .args(args)
        .envs(variables.iter().copied());
    if WITHOUT_LOCAL_ENV.load(Ordering::Relaxed) {
        for name in LOCAL_ENV {
            command.env_remove(name);
        }
    }
    // A hook has to keep its variables, which name the index of the commit. A unit test
    // must not: its repositories are its own.
    #[cfg(test)]
    testing::isolate(&mut command);
    command
}

fn not_started(source: std::io::Error) -> Error {
    Error::Spawn {
        program: "git".to_owned(),
        source,
    }
}

fn output(
    dir: &Path,
    args: &[&str],
    variables: &[(&str, &str)],
) -> Result<std::process::Output, Error> {
    command(dir, args, variables)
        .stdin(Stdio::null())
        .output()
        .map_err(not_started)
}

/// Runs git with `input` on its standard input.
fn output_given(dir: &Path, args: &[&str], input: &[u8]) -> Result<std::process::Output, Error> {
    let mut child = command(dir, args, &[])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(not_started)?;
    let stdin = child.stdin.take();
    // git can print while it still reads. A pipe holds only so much, so the input is
    // written while the output is read, or each side could wait for the other.
    std::thread::scope(|scope| {
        scope.spawn(move || {
            if let Some(mut stdin) = stdin {
                // git closes its end when it fails, and its exit status says that it did.
                let _ = stdin.write_all(input);
            }
        });
        child.wait_with_output()
    })
    .map_err(not_started)
}

/// Fails only when git cannot be started.
pub(crate) fn run(dir: &Path, args: &[&str]) -> Result<Output, Error> {
    run_with(dir, args, &[])
}

/// Fails only when git cannot be started.
pub(crate) fn run_with(
    dir: &Path,
    args: &[&str],
    variables: &[(&str, &str)],
) -> Result<Output, Error> {
    let output = output(dir, args, variables)?;
    Ok(Output {
        success: output.status.success(),
        code: output.status.code(),
        stdout: String::from_utf8_lossy_owned(output.stdout),
        stderr: String::from_utf8_lossy_owned(output.stderr),
    })
}

/// The error for a git command that exited with a failure, with what it printed.
fn failed(args: &[&str], stderr: &str) -> Error {
    Error::Command {
        command: describe(args),
        detail: stderr.trim().to_owned(),
    }
}

/// Returns standard output. Fails when the command exits with a failure.
pub(crate) fn run_ok(dir: &Path, args: &[&str]) -> Result<String, Error> {
    let output = run(dir, args)?;
    if output.success {
        Ok(output.stdout)
    } else {
        Err(failed(args, &output.stderr))
    }
}

/// Runs `git grep` with `args` and returns what it printed, which is nothing when no
/// line matches. The user's configuration can color the output and add a line number and
/// a column to each line (`color.ui`, `color.grep`, `grep.lineNumber`, `grep.column`).
/// Color and columns are turned off here, and `args` say whether lines are numbered.
pub(crate) fn grep(dir: &Path, args: &[&str]) -> Result<String, Error> {
    let mut all = vec!["grep", "--no-color", "--no-column"];
    all.extend_from_slice(args);
    let output = run(dir, &all)?;
    match output.code {
        Some(0) => Ok(output.stdout),
        // No line matched.
        Some(1) => Ok(String::new()),
        _ => Err(failed(&all, &output.stderr)),
    }
}

pub(crate) fn toplevel(dir: &Path) -> Result<PathBuf, Error> {
    let args = ["rev-parse", "--show-toplevel"];
    // git's messages in English, whatever the user's locale, so that the one for a
    // directory that is in no repository can be told from the others.
    let output = run_with(dir, &args, &[("LC_ALL", "C")])?;
    let root = output.stdout.trim_end_matches(['\r', '\n']);
    if output.success && !root.is_empty() {
        return Ok(PathBuf::from(root));
    }
    let outside = ["not a git repository", "must be run in a work tree"];
    if outside.iter().any(|said| output.stderr.contains(said)) {
        return Err(Error::NotARepository(dir.to_path_buf()));
    }
    // git found a repository and will not use it, as for one that another user owns.
    // Its own message says why and what to do about it.
    Err(failed(&args, &output.stderr))
}

/// The value of a git configuration key, or `None` when it is unset.
pub(crate) fn config(root: &Path, key: &str) -> Result<Option<String>, Error> {
    let args = ["config", "--get", key];
    let output = run(root, &args)?;
    match output.code {
        Some(0) => Ok(Some(output.stdout.trim().to_owned())),
        // The exit status that git-config documents for a key that is not set.
        Some(1) => Ok(None),
        _ => Err(failed(&args, &output.stderr)),
    }
}

/// An entry of the index.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Tracked {
    /// The file mode as git prints it, such as `100644` or `120000`.
    pub(crate) mode: String,
    /// 0 for a file that is staged. During a merge that is not resolved, a path has
    /// entries with stages 1 to 3 and none with 0.
    pub(crate) stage: u8,
    /// The path relative to the repository root. Bytes that are not UTF-8 are replaced.
    pub(crate) path: String,
    /// Whether the path is UTF-8. One that is not cannot be given back to git from
    /// `path`, and no record or artifact can have such a name.
    pub(crate) utf8: bool,
}

/// The mode git gives a symbolic link, which is what a locked annexed file is.
pub(crate) const SYMLINK_MODE: &str = "120000";

/// The files in the index at or under `paths`, which are relative to the repository
/// root. The paths are taken literally, so `*` and a leading `:` have no special meaning.
pub(crate) fn tracked(root: &Path, paths: &[&str]) -> Result<Vec<Tracked>, Error> {
    let mut args = vec!["--literal-pathspecs", "ls-files", "--stage", "-z", "--"];
    args.extend(paths);
    let output = output(root, &args, &[])?;
    if output.status.success() {
        Ok(parse_tracked(&output.stdout))
    } else {
        Err(failed(&args, &String::from_utf8_lossy(&output.stderr)))
    }
}

/// The files in the index that match one of the glob patterns `patterns`, which are
/// relative to the repository root, and are not at or under one of the paths in `skip`.
/// `**/` matches any number of directories, none included.
pub(crate) fn tracked_matching(
    root: &Path,
    patterns: &[&str],
    skip: &[String],
) -> Result<Vec<Tracked>, Error> {
    let specs: Vec<String> = patterns
        .iter()
        .map(|pattern| format!(":(top,glob){pattern}"))
        .chain(
            skip.iter()
                .map(|path| format!(":(exclude,top,literal){path}")),
        )
        .collect();
    let mut args = vec!["ls-files", "--stage", "-z", "--"];
    args.extend(specs.iter().map(String::as_str));
    let output = output(root, &args, &[])?;
    if output.status.success() {
        Ok(parse_tracked(&output.stdout))
    } else {
        Err(failed(&args, &String::from_utf8_lossy(&output.stderr)))
    }
}

/// Most files named on one `git checkout-index` command line, to stay far below the
/// limit on the length of a command line.
const CHECKOUT_BATCH: usize = 200;

/// Writes the staged content of `paths` under `dir`, each at its path relative to the
/// repository root. Every path has to be a file in the index.
pub(crate) fn checkout_index(root: &Path, dir: &Path, paths: &[&str]) -> Result<(), Error> {
    // git appends each path to the prefix as text, so the prefix ends with a separator.
    let prefix = format!("--prefix={}/", dir.display());
    for batch in paths.chunks(CHECKOUT_BATCH) {
        let command = |options: &[&'static str]| {
            let mut args = vec!["checkout-index", "--force"];
            args.extend(options);
            args.extend([prefix.as_str(), "--"]);
            args.extend(batch);
            args
        };
        if run(root, &command(&[]))?.success {
            continue;
        }
        // git 2.36 and later refuse a path that a sparse checkout leaves out of the work
        // tree, and have an option to write it all the same. The files go to a
        // directory of their own, so that is what is wanted here. An older git has no
        // such option and refuses no such path, so it is given only after a failure.
        run_ok(root, &command(&["--ignore-skip-worktree-bits"]))?;
    }
    Ok(())
}

/// The path git uses for `name` inside the repository's git directory, such as
/// `hooks/pre-commit`. It follows `core.hooksPath` and, in a linked worktree, leads to
/// the directory that the worktrees share.
pub(crate) fn git_path(root: &Path, name: &str) -> Result<PathBuf, Error> {
    let stdout = run_ok(root, &["rev-parse", "--git-path", name])?;
    // git prints the path relative to the directory it ran in.
    Ok(root.join(stdout.trim_end_matches(['\r', '\n'])))
}

/// The repository's main worktree, when `root` is a linked worktree of it: the main work
/// tree, or the repository directory when it is bare. `None` when `root` is the main
/// worktree.
pub(crate) fn main_worktree(root: &Path) -> Result<Option<PathBuf>, Error> {
    let dirs = run_ok(
        root,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-dir",
            "--git-common-dir",
        ],
    )?;
    let mut dirs = dirs.lines();
    let (own, common) = (dirs.next(), dirs.next());
    if own == common {
        return Ok(None);
    }
    let args = ["worktree", "list", "--porcelain", "-z"];
    let listed = run_ok(root, &args)?;
    // git lists the main worktree first.
    listed
        .split('\0')
        .next()
        .and_then(|entry| entry.strip_prefix("worktree "))
        .map(|path| Some(PathBuf::from(path)))
        .ok_or_else(|| Error::Command {
            command: describe(&args),
            detail: "the list does not start with a worktree".to_owned(),
        })
}

/// Parses `git ls-files --stage -z`: `<mode> <object> <stage>\t<path>` entries separated
/// by NUL.
fn parse_tracked(stdout: &[u8]) -> Vec<Tracked> {
    stdout
        .split(|byte| *byte == 0)
        .filter_map(|entry| {
            let tab = entry.iter().position(|byte| *byte == b'\t')?;
            // The mode, the object name, and the stage are ASCII. The path is whatever
            // bytes the file name has.
            let info = std::str::from_utf8(&entry[..tab]).ok()?;
            let path = &entry[tab + 1..];
            let mut info = info.split(' ');
            let mode = info.next()?;
            let stage = info.nth(1)?.parse().ok()?;
            Some(Tracked {
                mode: mode.to_owned(),
                stage,
                path: String::from_utf8_lossy(path).into_owned(),
                utf8: std::str::from_utf8(path).is_ok(),
            })
        })
        .collect()
}

/// The paths among `paths` that were added with `git add --intent-to-add`. The index
/// lists such a path, with no content, and a commit would not hold the file.
pub(crate) fn intent_to_add(root: &Path, paths: &[&str]) -> Result<Vec<String>, Error> {
    // Against the index, the work tree file of such a path counts as added. A file
    // that is staged counts as modified at most, and an untracked one is not compared.
    // `git diff` lists the same paths and can write the index
    // (epistem/git-diff-writes-index.md).
    let mut args = vec![
        "--literal-pathspecs",
        "diff-files",
        "--ita-invisible-in-index",
        "--name-only",
        "--diff-filter=A",
        "-z",
        "--",
    ];
    args.extend(paths);
    Ok(nul_separated(&run_ok(root, &args)?))
}

/// What `git check-ignore` says about a path.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Ignored {
    No,
    /// git ignores the path and does not track it.
    Yes,
    /// git cannot say, in its own words. A path inside a submodule is refused this way.
    Refused(String),
}

/// What git says about each of `paths`, in their order. One git process answers for all
/// of them, unless git refuses a path: it stops there, so each path is then asked about
/// by itself.
pub(crate) fn ignored(root: &Path, paths: &[&str]) -> Result<Vec<Ignored>, Error> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let mut input = Vec::new();
    for path in paths {
        input.extend_from_slice(path.as_bytes());
        input.push(0);
    }
    let output = output_given(root, &["check-ignore", "--stdin", "-z"], &input)?;
    // 0 when git ignores one of the paths, and 1 when it ignores none.
    if !matches!(output.status.code(), Some(0 | 1)) {
        return paths.iter().map(|path| is_ignored(root, path)).collect();
    }
    // git prints each ignored path as it was given.
    let stdout = String::from_utf8_lossy(&output.stdout);
    let listed: BTreeSet<&str> = stdout.split('\0').collect();
    Ok(paths
        .iter()
        .map(|path| {
            if listed.contains(path) {
                Ignored::Yes
            } else {
                Ignored::No
            }
        })
        .collect())
}

fn is_ignored(root: &Path, path: &str) -> Result<Ignored, Error> {
    let output = run(root, &["check-ignore", "--", path])?;
    Ok(match output.code {
        // git prints the path when it is ignored.
        Some(0) if !output.stdout.trim().is_empty() => Ignored::Yes,
        Some(0 | 1) => Ignored::No,
        _ => Ignored::Refused(
            output
                .stderr
                .trim()
                .trim_start_matches("fatal: ")
                .to_owned(),
        ),
    })
}

fn nul_separated(stdout: &str) -> Vec<String> {
    stdout
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .collect()
}

pub(crate) fn is_commit(root: &Path, rev: &str) -> Result<bool, Error> {
    Ok(commit_id(root, rev)?.is_some())
}

/// The full id of the commit that `rev` names, or `None` when it names no commit that
/// this clone has. `rev` is taken as a revision whatever it starts with.
pub(crate) fn commit_id(root: &Path, rev: &str) -> Result<Option<String>, Error> {
    let spec = format!("{rev}^{{commit}}");
    let args = [
        "rev-parse",
        "--verify",
        "--quiet",
        "--end-of-options",
        &spec,
    ];
    let output = run(root, &args)?;
    let id = output.stdout.trim();
    match output.code {
        Some(0) if !id.is_empty() => Ok(Some(id.to_owned())),
        // The exit status for a name that is no commit: epistem/git-absent-or-unreadable.md
        Some(0 | 1) => Ok(None),
        _ => Err(failed(&args, &output.stderr)),
    }
}

/// Whether the commit `rev` has a file at `path` (relative to the repository root), or
/// the index when `rev` is empty. A directory and a submodule are not files, and a path
/// whose merge is not resolved has no file in the index.
fn has_file(root: &Path, rev: &str, path: &str) -> Result<bool, Error> {
    if rev.is_empty() {
        let entries = tracked(root, &[path])?;
        return Ok(entries
            .iter()
            .any(|entry| entry.stage == 0 && entry.path == path));
    }
    if commit_id(root, rev)?.is_none() {
        return Ok(false);
    }
    // One entry for the path: `<mode> <type> <object>`, a tab, and the path.
    let listed = run_ok(root, &["ls-tree", "-z", rev, "--", path])?;
    Ok(nul_separated(&listed).iter().any(|entry| {
        entry
            .split_once('\t')
            .is_some_and(|(kind, name)| name == path && kind.split(' ').nth(1) == Some("blob"))
    }))
}

/// What a command that reads the file at `path` in `rev` stands for after it failed:
/// `None` when there is no such file, and its failure when there is one. git exits the
/// same way in both cases: epistem/git-absent-or-unreadable.md
fn absent_or_failed<T>(
    root: &Path,
    rev: &str,
    path: &str,
    args: &[&str],
    stderr: &[u8],
) -> Result<Option<T>, Error> {
    if has_file(root, rev, path)? {
        Err(failed(args, &String::from_utf8_lossy(stderr)))
    } else {
        Ok(None)
    }
}

/// The bytes of the file at `path` (relative to the repository root) as the commit `rev`
/// has it, or the index when `rev` is empty. `None` when there is no file at that path,
/// or the clone has no such commit.
pub(crate) fn blob_at(root: &Path, rev: &str, path: &str) -> Result<Option<Vec<u8>>, Error> {
    let spec = format!("{rev}:{path}");
    let args = ["cat-file", "blob", &spec];
    let output = output(root, &args, &[])?;
    if output.status.success() {
        return Ok(Some(output.stdout));
    }
    absent_or_failed(root, rev, path, &args, &output.stderr)
}

/// The staged content of the file at `path`, or `None` when the index has no such file
/// or its content is over `limit` bytes. The size is asked for first, so that a large
/// file is not read to find that out.
pub(crate) fn staged_bytes(
    root: &Path,
    path: &str,
    limit: usize,
) -> Result<Option<Vec<u8>>, Error> {
    let spec = format!(":{path}");
    let args = ["cat-file", "-s", &spec];
    let size = run(root, &args)?;
    if !size.success {
        return absent_or_failed(root, "", path, &args, size.stderr.as_bytes());
    }
    if size
        .stdout
        .trim()
        .parse::<usize>()
        .is_ok_and(|bytes| bytes <= limit)
    {
        blob_at(root, "", path)
    } else {
        Ok(None)
    }
}

/// The message of the commit `rev`, or `None` when the clone has no such commit.
pub(crate) fn commit_message(root: &Path, rev: &str) -> Result<Option<Vec<u8>>, Error> {
    let args = ["cat-file", "commit", rev];
    let output = output(root, &args, &[])?;
    if output.status.success() {
        Ok(Some(message_of(&output.stdout).to_vec()))
    } else if commit_id(root, rev)?.is_none() {
        Ok(None)
    } else {
        Err(failed(&args, &String::from_utf8_lossy(&output.stderr)))
    }
}

/// The message in a raw commit object, which follows the first empty line. The header
/// lines before it have none: an empty line inside a signature is written as one space.
fn message_of(commit: &[u8]) -> &[u8] {
    commit
        .windows(2)
        .position(|pair| pair == b"\n\n")
        .map_or(&[], |blank| &commit[blank + 2..])
}

/// Tracked files under `pathspec` that differ from `rev`: in the index when `staged`,
/// and in the work tree otherwise.
///
/// For the work tree the list can also hold a file whose timestamp changed and whose
/// content did not. `git diff` leaves such a file out by reading it, and then writes
/// the index, which a check must not do beside another git command
/// (epistem/git-diff-writes-index.md).
pub(crate) fn changed_since(
    root: &Path,
    rev: &str,
    pathspec: &str,
    staged: bool,
) -> Result<Vec<String>, Error> {
    let mut args = vec![
        "diff-index",
        "--ita-invisible-in-index",
        "--name-only",
        "-z",
    ];
    if staged {
        args.push("--cached");
    }
    args.extend([rev, "--", pathspec]);
    Ok(nul_separated(&run_ok(root, &args)?))
}

/// The files that match one of the glob patterns `patterns` and were moved since `rev`,
/// as the old path and the new one: in the index when `staged`, and in the work tree
/// otherwise. git counts a file as moved when most of its content is the same.
pub(crate) fn renamed_since(
    root: &Path,
    rev: &str,
    patterns: &[&str],
    staged: bool,
) -> Result<Vec<(String, String)>, Error> {
    let specs: Vec<String> = patterns
        .iter()
        .map(|pattern| format!(":(top,glob){pattern}"))
        .collect();
    let mut args = vec![
        "diff-index",
        "--find-renames",
        "--diff-filter=R",
        "--name-status",
        "-z",
    ];
    if staged {
        args.push("--cached");
    }
    args.extend([rev, "--"]);
    args.extend(specs.iter().map(String::as_str));
    // A status such as `R097`, the old path, and the new path, for each file.
    let fields = nul_separated(&run_ok(root, &args)?);
    Ok(fields
        .as_chunks::<3>()
        .0
        .iter()
        .map(|[_, old, new]| (old.clone(), new.clone()))
        .collect())
}

/// The id git would give `bytes` as an object: as the content of the file at `path`,
/// after the conversions git applies to that path when it stores the file, or as they
/// are when `path` is `None`. Nothing is written. `None` when git will not say, as for
/// a conversion that `core.safecrlf` forbids.
pub(crate) fn object_id(
    root: &Path,
    path: Option<&str>,
    bytes: &[u8],
) -> Result<Option<String>, Error> {
    let at = path.map(|path| format!("--path={path}"));
    let args = [
        "hash-object",
        at.as_deref().unwrap_or("--no-filters"),
        "--stdin",
    ];
    let output = output_given(root, &args, bytes)?;
    let id = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    Ok((output.status.success() && !id.is_empty()).then_some(id))
}

/// The content of `path` (relative to the repository root) at `rev`, or `None` when the
/// file does not exist there.
pub(crate) fn file_at(root: &Path, rev: &str, path: &str) -> Result<Option<String>, Error> {
    Ok(blob_at(root, rev, path)?.map(String::from_utf8_lossy_owned))
}

/// git commands for unit tests, cut off from the repository and the configuration of
/// whoever runs the tests.
///
/// `make test` runs from the hook of a commit, and git gives that hook variables that
/// name the commit's repository and index (`epistem/git-hook-environment.md`). A git
/// command that inherits them acts on that repository, whatever directory it is given.
#[cfg(test)]
pub(crate) mod testing {
    use std::path::Path;
    use std::process::Command;

    /// Removes the variables of [`LOCAL_ENV`](super::LOCAL_ENV) from `command` and keeps the
    /// user's and the system's git configuration out of it.
    pub(crate) fn isolate(command: &mut Command) {
        for name in super::LOCAL_ENV {
            command.env_remove(name);
        }
        command
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1");
    }

    /// Runs git in `dir` for a test's own setup, as a fixed author, and returns what it
    /// printed. Panics when git fails.
    pub(crate) fn git(dir: &Path, args: &[&str]) -> String {
        let mut command = Command::new("git");
        command
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
            .env("GIT_COMMITTER_NAME", "Test")
            .env("GIT_COMMITTER_EMAIL", "test@example.invalid");
        isolate(&mut command);
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{git, isolate};
    use super::*;

    #[test]
    fn the_message_of_a_commit_follows_its_headers() {
        let commit = b"tree 4b825dc642cb6eb9a060e54bf8d69288fbee4904\n\
                       author A <a@example.invalid> 1763100000 +0000\n\
                       committer A <a@example.invalid> 1763100000 +0000\n\
                       gpgsig -----BEGIN PGP SIGNATURE-----\n \n abc\n -----END PGP SIGNATURE-----\n\
                       \n\
                       Set the limit\n\nThe API rejects more than 50 jobs.\n";
        assert_eq!(
            message_of(commit),
            b"Set the limit\n\nThe API rejects more than 50 jobs.\n"
        );
        assert_eq!(message_of(b"tree 4b82\n"), b"");
    }

    #[test]
    fn reads_modes_stages_and_paths_from_ls_files() {
        let stdout = b"120000 af99bbdc492df87b5505b46880cde4d705414bfd 0\tepistem/.artifacts/r/a.bin\0\
                      100644 b9bca019c83a65e6d717d0b6da86215f45dde1b3 2\tepistem/.artifacts/r/with tab\tname\0\
                      100644 b9bca019c83a65e6d717d0b6da86215f45dde1b3 0\tepistem/bad\xff.md\0";
        assert_eq!(
            parse_tracked(stdout),
            [
                Tracked {
                    mode: "120000".to_owned(),
                    stage: 0,
                    path: "epistem/.artifacts/r/a.bin".to_owned(),
                    utf8: true,
                },
                Tracked {
                    mode: "100644".to_owned(),
                    stage: 2,
                    path: "epistem/.artifacts/r/with tab\tname".to_owned(),
                    utf8: true,
                },
                // A name that is not UTF-8 is kept, marked, with the byte replaced.
                Tracked {
                    mode: "100644".to_owned(),
                    stage: 0,
                    path: "epistem/bad\u{fffd}.md".to_owned(),
                    utf8: false,
                },
            ]
        );
    }

    #[test]
    fn the_list_has_every_variable_that_git_reports() {
        let temp = tempfile::tempdir().unwrap();
        let reported = git(temp.path(), &["rev-parse", "--local-env-vars"]);
        let missing: Vec<&str> = reported
            .lines()
            .filter(|name| !LOCAL_ENV.contains(name))
            .collect();
        assert_eq!(missing, Vec::<&str>::new());
    }

    #[test]
    fn an_isolated_command_does_not_act_on_the_repository_of_a_hook() {
        let temp = tempfile::tempdir().unwrap();
        let hooked = temp.path().join("hooked");
        let own = temp.path().join("own");
        std::fs::create_dir_all(&hooked).unwrap();
        std::fs::create_dir_all(&own).unwrap();
        git(&hooked, &["init", "--quiet"]);
        git(
            &hooked,
            &["commit", "--quiet", "--allow-empty", "--message", "first"],
        );
        let head = git(&hooked, &["rev-parse", "HEAD"]);

        // What a hook of a commit in a linked worktree passes on.
        let as_from_the_hook = |args: &[&str]| {
            let mut command = Command::new("git");
            command
                .arg("-C")
                .arg(&own)
                .args(args)
                .env("GIT_DIR", hooked.join(".git"))
                .env("GIT_INDEX_FILE", hooked.join(".git/index"))
                .env("GIT_AUTHOR_NAME", "Test")
                .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
                .env("GIT_COMMITTER_NAME", "Test")
                .env("GIT_COMMITTER_EMAIL", "test@example.invalid");
            isolate(&mut command);
            assert!(command.status().unwrap().success(), "git {args:?}");
        };
        as_from_the_hook(&["init", "--quiet"]);
        std::fs::write(own.join("file.txt"), "text\n").unwrap();
        as_from_the_hook(&["add", "--all"]);
        as_from_the_hook(&["commit", "--quiet", "--message", "store"]);

        assert!(own.join(".git").is_dir());
        assert_eq!(git(&own, &["ls-files"]), "file.txt\n");
        assert_eq!(git(&hooked, &["rev-parse", "HEAD"]), head);
        assert_eq!(git(&hooked, &["ls-files"]), "");
    }

    /// A repository whose one commit holds `src/a.rs`, with `src/new.rs` staged.
    fn repository() -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        git(&root, &["init", "--quiet"]);
        std::fs::create_dir(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.rs"), "a\n").unwrap();
        git(&root, &["add", "src"]);
        git(&root, &["commit", "--quiet", "--message", "first"]);
        std::fs::write(root.join("src/new.rs"), "new\n").unwrap();
        git(&root, &["add", "src/new.rs"]);
        (temp, root)
    }

    #[test]
    fn a_file_or_a_commit_that_is_not_there_is_none() {
        let (_temp, root) = repository();
        assert_eq!(
            blob_at(&root, "HEAD", "src/a.rs").unwrap().as_deref(),
            Some(&b"a\n"[..])
        );
        assert_eq!(
            file_at(&root, "HEAD", "src/a.rs").unwrap().as_deref(),
            Some("a\n")
        );
        assert_eq!(
            blob_at(&root, "", "src/new.rs").unwrap().as_deref(),
            Some(&b"new\n"[..])
        );
        let absent = [
            ("HEAD", "src/b.rs"),
            // A directory is not a file, and a staged file is not in the commit.
            ("HEAD", "src"),
            ("HEAD", "src/new.rs"),
            ("nope", "src/a.rs"),
            ("", "src/b.rs"),
            ("", "src"),
        ];
        for (rev, path) in absent {
            assert_eq!(blob_at(&root, rev, path).unwrap(), None, "{rev}:{path}");
        }

        let head = commit_id(&root, "HEAD").unwrap().unwrap();
        assert_eq!(head.len(), 40, "{head}");
        let tree = git(&root, &["rev-parse", "HEAD^{tree}"]);
        for no_commit in ["nope", "", "--all", "a b", tree.trim()] {
            assert_eq!(commit_id(&root, no_commit).unwrap(), None, "{no_commit}");
            assert_eq!(commit_message(&root, no_commit).unwrap(), None);
        }
        assert_eq!(
            commit_message(&root, &head).unwrap().as_deref(),
            Some(&b"first\n"[..])
        );

        assert_eq!(staged_bytes(&root, "src/b.rs", 10).unwrap(), None);
        // A file over the limit is not read.
        assert_eq!(staged_bytes(&root, "src/new.rs", 3).unwrap(), None);
        assert_eq!(
            staged_bytes(&root, "src/new.rs", 4).unwrap().as_deref(),
            Some(&b"new\n"[..])
        );
        assert_eq!(config(&root, "epistem.unset").unwrap(), None);
    }

    #[test]
    fn a_repository_without_a_commit_has_no_file_at_head() {
        let temp = tempfile::tempdir().unwrap();
        git(temp.path(), &["init", "--quiet"]);
        assert_eq!(commit_id(temp.path(), "HEAD").unwrap(), None);
        assert_eq!(blob_at(temp.path(), "HEAD", "src/a.rs").unwrap(), None);
    }

    #[test]
    fn a_file_that_git_cannot_read_is_a_failure_and_not_an_absent_file() {
        let (_temp, root) = repository();
        let id = git(&root, &["rev-parse", "HEAD:src/a.rs"]);
        let (directory, name) = id.trim().split_at(2);
        let object = root.join(".git/objects").join(directory).join(name);
        let mut permissions = std::fs::metadata(&object).unwrap().permissions();
        #[expect(
            clippy::permissions_set_readonly_false,
            reason = "the file is in the test's own directory"
        )]
        permissions.set_readonly(false);
        std::fs::set_permissions(&object, permissions).unwrap();
        std::fs::write(&object, "not an object").unwrap();

        for read in [
            blob_at(&root, "HEAD", "src/a.rs").map(drop),
            file_at(&root, "HEAD", "src/a.rs").map(drop),
        ] {
            let error = read.unwrap_err();
            assert!(
                matches!(
                    &error,
                    Error::Command { command, detail }
                        if command == "git cat-file blob HEAD:src/a.rs" && !detail.is_empty()
                ),
                "{error:?}"
            );
        }
        // A path that the commit does not have is still told apart.
        assert_eq!(blob_at(&root, "HEAD", "src/b.rs").unwrap(), None);
    }
}
