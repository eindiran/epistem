//! Runs `git` in a repository and reads the few things epistem needs from it.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::error::Error;

pub(crate) struct Output {
    pub(crate) success: bool,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

/// The command line as shown in error messages.
pub(crate) fn describe(args: &[&str]) -> String {
    format!("git {}", args.join(" "))
}

fn output(
    dir: &Path,
    args: &[&str],
    variables: &[(&str, &str)],
) -> Result<std::process::Output, Error> {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .envs(variables.iter().copied())
        .stdin(Stdio::null())
        .output()
        .map_err(|source| Error::Spawn {
            program: "git".to_owned(),
            source,
        })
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
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

/// Returns standard output. Fails when the command exits with a failure.
pub(crate) fn run_ok(dir: &Path, args: &[&str]) -> Result<String, Error> {
    let output = run(dir, args)?;
    if output.success {
        Ok(output.stdout)
    } else {
        Err(Error::Command {
            command: describe(args),
            detail: output.stderr.trim().to_owned(),
        })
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
    Err(Error::Command {
        command: describe(&args),
        detail: output.stderr.trim().to_owned(),
    })
}

/// The value of a git configuration key, or `None` when it is unset.
pub(crate) fn config(root: &Path, key: &str) -> Result<Option<String>, Error> {
    let output = run(root, &["config", "--get", key])?;
    Ok(output.success.then(|| output.stdout.trim().to_owned()))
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
        Err(Error::Command {
            command: describe(&args),
            detail: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        })
    }
}

/// The files in the index that match one of the glob patterns `patterns`, which are
/// relative to the repository root. `**/` matches any number of directories, none
/// included.
pub(crate) fn tracked_matching(root: &Path, patterns: &[&str]) -> Result<Vec<Tracked>, Error> {
    let specs: Vec<String> = patterns
        .iter()
        .map(|pattern| format!(":(top,glob){pattern}"))
        .collect();
    let mut args = vec!["ls-files", "--stage", "-z", "--"];
    args.extend(specs.iter().map(String::as_str));
    let output = output(root, &args, &[])?;
    if output.status.success() {
        Ok(parse_tracked(&output.stdout))
    } else {
        Err(Error::Command {
            command: describe(&args),
            detail: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        })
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
        let mut args = vec!["checkout-index", "--force", prefix.as_str(), "--"];
        args.extend(batch);
        run_ok(root, &args)?;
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
    let mut args = vec![
        "--literal-pathspecs",
        "diff",
        "--name-only",
        "--diff-filter=A",
        "-z",
        "--",
    ];
    args.extend(paths);
    Ok(nul_separated(&run_ok(root, &args)?))
}

/// Whether git ignores `path` and does not track it.
pub(crate) fn is_ignored(root: &Path, path: &str) -> Result<bool, Error> {
    // git prints the path when it is ignored. The exit code is 1 when it is not, which
    // is not a failure here.
    let output = run(root, &["check-ignore", "--", path])?;
    Ok(output.success && !output.stdout.trim().is_empty())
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
    Ok((output.success && !id.is_empty()).then(|| id.to_owned()))
}

/// The bytes of the file at `path` (relative to the repository root) as the commit `rev`
/// has it, or `None` when the commit has no file there or the clone has no such commit.
pub(crate) fn blob_at(root: &Path, rev: &str, path: &str) -> Result<Option<Vec<u8>>, Error> {
    let spec = format!("{rev}:{path}");
    let output = output(root, &["cat-file", "blob", &spec], &[])?;
    Ok(output.status.success().then_some(output.stdout))
}

/// The message of the commit `rev`, or `None` when the clone has no such commit.
pub(crate) fn commit_message(root: &Path, rev: &str) -> Result<Option<Vec<u8>>, Error> {
    let output = output(root, &["cat-file", "commit", rev], &[])?;
    Ok(output
        .status
        .success()
        .then(|| message_of(&output.stdout).to_vec()))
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
pub(crate) fn changed_since(
    root: &Path,
    rev: &str,
    pathspec: &str,
    staged: bool,
) -> Result<Vec<String>, Error> {
    let mut args = vec!["diff", "--name-only", "-z"];
    if staged {
        args.push("--cached");
    }
    args.extend([rev, "--", pathspec]);
    let stdout = run_ok(root, &args)?;
    Ok(stdout
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .collect())
}

/// The content of `path` (relative to the repository root) at `rev`, or `None` when the
/// file does not exist there.
pub(crate) fn file_at(root: &Path, rev: &str, path: &str) -> Result<Option<String>, Error> {
    let spec = format!("{rev}:{path}");
    let output = run(root, &["show", &spec])?;
    Ok(output.success.then_some(output.stdout))
}

#[cfg(test)]
mod tests {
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
}
