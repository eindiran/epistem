//! Wraps git-annex, which stores artifact content. Every operation runs `git annex`,
//! except the two that tell an annexed file without its content by what the work tree
//! has in its place. Nothing here reads or writes git-annex's own files.

use std::fmt;
use std::fs;
use std::path::Path;

use serde::Deserialize;

use crate::error::Error;
use crate::git;

/// The oldest git-annex that may be used. See epistem/annex-min-version.md
pub(crate) const MIN_VERSION: Version = Version {
    major: 10,
    date: 20_261_026,
};

/// A git-annex version such as `10.20261113`: a major number and a release date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Version {
    major: u32,
    date: u32,
}

impl Version {
    /// Parses the output of `git annex version --raw`. A build suffix after the date,
    /// such as `-g5a8b2a8`, is ignored.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let (major, rest) = text.trim().split_once('.')?;
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        Some(Self {
            major: major.parse().ok()?,
            date: rest[..digits].parse().ok()?,
        })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.date)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Availability {
    Usable,
    TooOld(Version),
    /// git-annex could not be run or printed a version that cannot be read. Holds what
    /// it reported.
    Missing(String),
}

/// The environment variables that every git-annex process is given on the operating
/// system `os`, a value of [`std::env::consts::OS`]. See epistem/annex-c-locale.md
fn child_environment(os: &str) -> &'static [(&'static str, &'static str)] {
    if os == "linux" {
        &[("LC_ALL", "C.UTF-8")]
    } else {
        &[]
    }
}

/// Fails only when git cannot be started.
fn run(root: &Path, args: &[&str]) -> Result<git::Output, Error> {
    git::run_with(root, args, child_environment(std::env::consts::OS))
}

pub(crate) fn probe(root: &Path) -> Result<Availability, Error> {
    let output = run(root, &["annex", "version", "--raw"])?;
    if !output.success {
        let reason = output
            .stderr
            .lines()
            .next()
            .unwrap_or("git annex version failed");
        return Ok(Availability::Missing(reason.to_owned()));
    }
    Ok(match Version::parse(&output.stdout) {
        Some(version) if version < MIN_VERSION => Availability::TooOld(version),
        Some(_) => Availability::Usable,
        None => Availability::Missing(format!("unrecognized version `{}`", output.stdout.trim())),
    })
}

/// Fails unless git-annex is installed and at least [`MIN_VERSION`].
pub(crate) fn require(root: &Path) -> Result<(), Error> {
    match probe(root)? {
        Availability::Usable => Ok(()),
        Availability::TooOld(found) => Err(Error::AnnexTooOld {
            found: found.to_string(),
            minimum: MIN_VERSION.to_string(),
        }),
        Availability::Missing(reason) => Err(Error::AnnexUnavailable(reason)),
    }
}

pub(crate) fn is_initialized(root: &Path) -> Result<bool, Error> {
    Ok(git::config(root, "annex.uuid")?.is_some_and(|uuid| !uuid.is_empty()))
}

/// The first line that a failed git-annex command printed on standard error. The lines
/// after it are a Haskell exception report of the same failure.
fn first_line(stderr: &str) -> String {
    stderr
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("no reason given")
        .to_owned()
}

/// Returns standard output. Fails when the command exits with a failure.
fn run_ok(root: &Path, args: &[&str]) -> Result<String, Error> {
    let output = run(root, args)?;
    if output.success {
        Ok(output.stdout)
    } else {
        Err(Error::Command {
            command: git::describe(args),
            detail: first_line(&output.stderr),
        })
    }
}

pub(crate) fn init(root: &Path) -> Result<(), Error> {
    run_ok(root, &["annex", "init"]).map(drop)
}

/// Whether `git annex add` puts a file under a dot directory into the annex. Without
/// `annex.dotfiles` it adds such a file to git as an ordinary blob.
pub(crate) fn dotfiles_enabled(root: &Path) -> Result<bool, Error> {
    // A value in the clone's git config overrides the one stored on the git-annex branch.
    let local = git::run(root, &["config", "--type=bool", "--get", "annex.dotfiles"])?;
    if local.success {
        return Ok(local.stdout.trim() == "true");
    }
    let shared = run_ok(root, &["annex", "config", "--get", "annex.dotfiles"])?;
    Ok(shared.trim() == "true")
}

/// Sets `annex.dotfiles` on the git-annex branch, which applies it to every clone.
pub(crate) fn enable_dotfiles(root: &Path) -> Result<(), Error> {
    run_ok(
        root,
        &["annex", "config", "--set", "annex.dotfiles", "true"],
    )
    .map(drop)
}

/// One line of `--json` output. Commands differ in which fields they print.
#[derive(Debug, Deserialize)]
struct Line {
    success: bool,
    #[serde(default)]
    file: Option<String>,
    #[serde(default)]
    key: Option<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default, rename = "error-messages")]
    error_messages: Vec<String>,
    #[serde(default)]
    whereis: Vec<serde_json::Value>,
    #[serde(default)]
    untrusted: Vec<serde_json::Value>,
}

impl Line {
    fn failure(&self) -> String {
        let mut parts: Vec<&str> = self.error_messages.iter().map(|text| text.trim()).collect();
        if let Some(note) = &self.note {
            parts.push(note.trim());
        }
        parts.retain(|part| !part.is_empty());
        if parts.is_empty() {
            "no reason given".to_owned()
        } else {
            parts.join("; ")
        }
    }
}

fn parse_lines(command: &str, stdout: &str) -> Result<Vec<Line>, Error> {
    stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str(line).map_err(|source| Error::AnnexOutput {
                command: command.to_owned(),
                source,
            })
        })
        .collect()
}

/// git-annex exits with a failure when any file's action failed, and the JSON lines
/// carry the detail. The exit status alone is an error only when no line was printed,
/// which means the command could not run at all.
fn run_json(root: &Path, args: &[&str]) -> Result<Vec<Line>, Error> {
    let command = git::describe(args);
    let output = run(root, args)?;
    let lines = parse_lines(&command, &output.stdout)?;
    if lines.is_empty() && !output.success {
        return Err(Error::Command {
            command,
            detail: first_line(&output.stderr),
        });
    }
    Ok(lines)
}

/// Adds the file at `path` (relative to the repository root) to the annex as a locked
/// file and returns its key.
pub(crate) fn add(root: &Path, path: &str) -> Result<String, Error> {
    let args = [
        // A clone configured to add files unlocked would leave pointer text that reads
        // like content when the bytes are absent.
        "-c",
        "annex.addunlocked=false",
        "annex",
        "add",
        "--json",
        "--json-error-messages",
        // `annex.largefiles` could otherwise send a small artifact to git as a blob.
        "--force-large",
        // Stems cite keys of the form `SHA256E-s<size>--<sha256>.<ext>`.
        "--backend=SHA256E",
        "--",
        path,
    ];
    let lines = run_json(root, &args)?;
    if let Some(failed) = lines.iter().find(|line| !line.success) {
        return Err(Error::Command {
            command: git::describe(&args),
            detail: failed.failure(),
        });
    }
    match lines.into_iter().find_map(|line| line.key) {
        Some(key) => Ok(key),
        // git-annex prints nothing for a file that is already annexed and unchanged. It
        // also prints nothing, and exits with success, for a file that it left alone,
        // as it does with a name it cannot decode. Then the file has no key.
        None => lookup_key(root, path).map_err(|error| match error {
            Error::Command { .. } => Error::Command {
                command: git::describe(&args),
                detail: format!("git-annex reported no file and annexed nothing for {path}"),
            },
            other => other,
        }),
    }
}

/// The key of the annexed file at `path`. Fails when the file is not annexed.
pub(crate) fn lookup_key(root: &Path, path: &str) -> Result<String, Error> {
    let args = ["annex", "lookupkey", "--", path];
    let output = run(root, &args)?;
    let key = output.stdout.trim();
    if output.success && !key.is_empty() {
        Ok(key.to_owned())
    } else {
        Err(Error::Command {
            command: git::describe(&args),
            detail: format!("{path} is not an annexed file"),
        })
    }
}

/// Fetches the content of the annexed file at `path` from a remote. Does nothing when
/// the content is already present.
pub(crate) fn get(root: &Path, path: &str) -> Result<(), Error> {
    let args = [
        "annex",
        "get",
        "--json",
        "--json-error-messages",
        "--",
        path,
    ];
    let lines = run_json(root, &args)?;
    match lines.iter().find(|line| !line.success) {
        Some(failed) => Err(Error::Command {
            command: git::describe(&args),
            detail: failed.failure(),
        }),
        None => Ok(()),
    }
}

/// How the small text file starts that stands for the content of an unlocked annexed
/// file: in the index, and in a work tree that does not have the content.
const POINTER_PREFIX: &[u8] = b"/annex/objects/";

/// The largest file that git-annex reads as such a pointer.
pub(crate) const MAX_POINTER_BYTES: usize = 32 * 1024;

/// Whether `bytes` are a pointer to annexed content and not the content.
pub(crate) fn is_pointer(bytes: &[u8]) -> bool {
    bytes.starts_with(POINTER_PREFIX) && bytes.len() <= MAX_POINTER_BYTES
}

/// Whether `path` is the symbolic link of a locked annexed file whose content this
/// clone does not have.
pub(crate) fn is_link_without_content(path: &Path) -> bool {
    fs::read_link(path).is_ok_and(|target| {
        target
            .as_os_str()
            .as_encoded_bytes()
            .windows(POINTER_PREFIX.len() - 1)
            .any(|window| window == &POINTER_PREFIX[1..])
    }) && !path.exists()
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Located {
    /// The path relative to the repository root.
    pub(crate) path: String,
    pub(crate) key: String,
    pub(crate) copies: usize,
}

/// The annexed files under `dir` (relative to the repository root). Files that are
/// tracked there and not annexed are left out.
pub(crate) fn whereis(root: &Path, dir: &str) -> Result<Vec<Located>, Error> {
    let lines = run_json(
        root,
        &[
            "annex",
            "whereis",
            "--json",
            "--json-error-messages",
            "--",
            dir,
        ],
    )?;
    Ok(located(lines))
}

fn located(lines: Vec<Line>) -> Vec<Located> {
    lines
        .into_iter()
        .filter_map(|line| {
            Some(Located {
                copies: line.whereis.len() + line.untrusted.len(),
                path: line.file?,
                key: line.key?,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use super::*;

    #[test]
    fn git_annex_gets_a_utf8_locale_on_linux_and_its_own_environment_elsewhere() {
        assert_eq!(child_environment("linux"), [("LC_ALL", "C.UTF-8")]);
        assert_eq!(child_environment("macos"), []);
        assert_eq!(child_environment("windows"), []);
    }

    #[test]
    fn versions_compare_by_major_then_date() {
        let parse = |text| Version::parse(text).unwrap();
        assert!(parse("10.20261025") < MIN_VERSION);
        assert!(parse("10.20261026") >= MIN_VERSION);
        assert!(parse("10.20261113\n") >= MIN_VERSION);
        assert!(parse("8.20991231") < MIN_VERSION);
        assert!(parse("11.20200101") >= MIN_VERSION);
    }

    #[test]
    fn a_build_suffix_is_ignored() {
        assert_eq!(
            Version::parse("10.20250630-g5a8b2a8"),
            Version::parse("10.20250630")
        );
        assert_eq!(
            Version::parse("10.20250630").unwrap().to_string(),
            "10.20250630"
        );
    }

    #[test]
    fn text_that_is_not_a_version_is_rejected() {
        for text in [
            "",
            "10",
            "ten.20261113",
            "10.x",
            "git-annex version: 10.20261113",
        ] {
            assert_eq!(Version::parse(text), None, "{text:?}");
        }
    }

    // Output captured from git-annex 10.20261113.
    const WHEREIS: &str = concat!(
        r#"{"command":"whereis","error-messages":[],"file":"epistem/.artifacts/r/a.bin","input":["epistem/.artifacts"],"key":"SHA256E-s3000--72ac.bin","note":"1 copy\n\t800e431f -- probe [here]\n","success":true,"untrusted":[],"whereis":[{"description":"probe","here":true,"urls":[],"uuid":"800e431f"}]}"#,
        "\n",
        r#"{"command":"whereis","error-messages":[],"file":"epistem/.artifacts/r/b.bin","input":["epistem/.artifacts"],"key":"SHA256E-s10--11aa.bin","note":"0 copies","success":false,"untrusted":[],"whereis":[]}"#,
        "\n",
    );

    #[test]
    fn whereis_output_gives_keys_and_copy_counts() {
        let lines = parse_lines("git annex whereis", WHEREIS).unwrap();
        assert_eq!(
            located(lines),
            [
                Located {
                    path: "epistem/.artifacts/r/a.bin".to_owned(),
                    key: "SHA256E-s3000--72ac.bin".to_owned(),
                    copies: 1
                },
                Located {
                    path: "epistem/.artifacts/r/b.bin".to_owned(),
                    key: "SHA256E-s10--11aa.bin".to_owned(),
                    copies: 0
                },
            ]
        );
    }

    #[test]
    fn a_failed_action_reports_what_git_annex_said() {
        let stdout = r#"{"command":"get","error-messages":["  remote unreachable\n"],"file":"a.bin","input":["a.bin"],"key":"K","note":"not available","success":false,"wanted":[]}"#;
        let lines = parse_lines("git annex get", stdout).unwrap();
        assert_eq!(lines[0].failure(), "remote unreachable; not available");
    }

    #[test]
    fn output_that_is_not_json_is_an_error() {
        let err = parse_lines("git annex get", "get a.bin ok\n").unwrap_err();
        assert_matches!(err, Error::AnnexOutput { .. });
    }
}
