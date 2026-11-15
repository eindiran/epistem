//! Runs `git` in a repository and reads the few things epistem needs from it.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::error::Error;

/// What a finished command printed and whether it succeeded.
pub(crate) struct Output {
    pub(crate) success: bool,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

/// The command line as shown in error messages.
pub(crate) fn describe(args: &[&str]) -> String {
    format!("git {}", args.join(" "))
}

/// Runs `git` with `args` in `dir`. Fails only when git cannot be started.
pub(crate) fn run(dir: &Path, args: &[&str]) -> Result<Output, Error> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|source| Error::Spawn {
            program: "git".to_owned(),
            source,
        })?;
    Ok(Output {
        success: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

/// Runs `git` with `args` in `dir` and returns its standard output. Fails when the
/// command exits with a failure.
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

/// The root of the work tree that contains `dir`.
pub(crate) fn toplevel(dir: &Path) -> Result<PathBuf, Error> {
    let output = run(dir, &["rev-parse", "--show-toplevel"])?;
    let root = output.stdout.trim_end_matches(['\r', '\n']);
    if output.success && !root.is_empty() {
        Ok(PathBuf::from(root))
    } else {
        Err(Error::NotARepository(dir.to_path_buf()))
    }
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
    /// The path relative to the repository root.
    pub(crate) path: String,
}

/// The mode git gives a symbolic link, which is what a locked annexed file is.
pub(crate) const SYMLINK_MODE: &str = "120000";

/// The files in the index at or under `paths`, which are relative to the repository
/// root. The paths are taken literally, so `*` and a leading `:` have no special meaning.
pub(crate) fn tracked(root: &Path, paths: &[&str]) -> Result<Vec<Tracked>, Error> {
    let mut args = vec!["--literal-pathspecs", "ls-files", "--stage", "-z", "--"];
    args.extend(paths);
    Ok(parse_tracked(&run_ok(root, &args)?))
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

/// Parses `git ls-files --stage -z`: `<mode> <object> <stage>\t<path>` entries separated
/// by NUL.
fn parse_tracked(stdout: &str) -> Vec<Tracked> {
    stdout
        .split('\0')
        .filter_map(|entry| {
            let (info, path) = entry.split_once('\t')?;
            let mut info = info.split(' ');
            let mode = info.next()?;
            let stage = info.nth(1)?.parse().ok()?;
            Some(Tracked {
                mode: mode.to_owned(),
                stage,
                path: path.to_owned(),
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

/// Whether `rev` names a commit.
pub(crate) fn is_commit(root: &Path, rev: &str) -> Result<bool, Error> {
    let spec = format!("{rev}^{{commit}}");
    Ok(run(root, &["rev-parse", "--verify", "--quiet", &spec])?.success)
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
    fn reads_modes_and_paths_from_ls_files() {
        let stdout = "120000 af99bbdc492df87b5505b46880cde4d705414bfd 0\tepistem/.artifacts/r/a.bin\0\
                      100644 b9bca019c83a65e6d717d0b6da86215f45dde1b3 2\tepistem/.artifacts/r/with tab\tname\0";
        assert_eq!(
            parse_tracked(stdout),
            [
                Tracked {
                    mode: "120000".to_owned(),
                    stage: 0,
                    path: "epistem/.artifacts/r/a.bin".to_owned()
                },
                Tracked {
                    mode: "100644".to_owned(),
                    stage: 2,
                    path: "epistem/.artifacts/r/with tab\tname".to_owned()
                },
            ]
        );
    }
}
