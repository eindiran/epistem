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

/// A file in the index.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Tracked {
    /// The file mode as git prints it, such as `100644` or `120000`.
    pub(crate) mode: String,
    /// The path relative to the repository root.
    pub(crate) path: String,
}

/// The mode git gives a symbolic link, which is what a locked annexed file is.
pub(crate) const SYMLINK_MODE: &str = "120000";

/// The files in the index under `pathspec`, a path relative to the repository root.
pub(crate) fn tracked(root: &Path, pathspec: &str) -> Result<Vec<Tracked>, Error> {
    let stdout = run_ok(root, &["ls-files", "--stage", "-z", "--", pathspec])?;
    Ok(parse_tracked(&stdout))
}

/// Parses `git ls-files --stage -z`: `<mode> <object> <stage>\t<path>` entries separated
/// by NUL.
fn parse_tracked(stdout: &str) -> Vec<Tracked> {
    stdout
        .split('\0')
        .filter_map(|entry| {
            let (info, path) = entry.split_once('\t')?;
            let mode = info.split(' ').next()?;
            Some(Tracked {
                mode: mode.to_owned(),
                path: path.to_owned(),
            })
        })
        .collect()
}

/// Whether `rev` names a commit.
pub(crate) fn is_commit(root: &Path, rev: &str) -> Result<bool, Error> {
    let spec = format!("{rev}^{{commit}}");
    Ok(run(root, &["rev-parse", "--verify", "--quiet", &spec])?.success)
}

/// Tracked files under `pathspec` whose work tree content differs from `rev`.
pub(crate) fn changed_since(root: &Path, rev: &str, pathspec: &str) -> Result<Vec<String>, Error> {
    let stdout = run_ok(root, &["diff", "--name-only", "-z", rev, "--", pathspec])?;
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
                      100644 b9bca019c83a65e6d717d0b6da86215f45dde1b3 0\tepistem/.artifacts/r/with tab\tname\0";
        assert_eq!(
            parse_tracked(stdout),
            [
                Tracked {
                    mode: "120000".to_owned(),
                    path: "epistem/.artifacts/r/a.bin".to_owned()
                },
                Tracked {
                    mode: "100644".to_owned(),
                    path: "epistem/.artifacts/r/with tab\tname".to_owned()
                },
            ]
        );
    }
}
