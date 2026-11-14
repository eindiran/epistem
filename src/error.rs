//! The error type returned by every command.

use std::io;
use std::path::PathBuf;

/// A failure that stops a command.
///
/// Findings of `epistem check` are not errors of this type. They are printed, and the
/// exit code reports them.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The directory is not inside a git work tree.
    #[error("{} is not inside a git work tree", .0.display())]
    NotARepository(PathBuf),

    /// A file or directory could not be read.
    #[error("cannot read {}", .path.display())]
    Read {
        /// The path that was read.
        path: PathBuf,
        /// The underlying I/O error.
        source: io::Error,
    },

    /// A file or directory could not be created or written.
    #[error("cannot write {}", .path.display())]
    Write {
        /// The path that was written.
        path: PathBuf,
        /// The underlying I/O error.
        source: io::Error,
    },

    /// Standard output could not be written.
    #[error("cannot write output")]
    Output(#[source] io::Error),

    /// A program could not be started.
    #[error("cannot run `{program}`")]
    Spawn {
        /// The program name.
        program: String,
        /// The underlying I/O error.
        source: io::Error,
    },

    /// A git or git-annex command exited with a failure.
    #[error("`{command}` failed: {detail}")]
    Command {
        /// The command line that was run.
        command: String,
        /// What the command reported.
        detail: String,
    },

    /// git-annex printed JSON that could not be decoded.
    #[error("unexpected output from `{command}`")]
    AnnexOutput {
        /// The command line that was run.
        command: String,
        /// The decoding error.
        source: serde_json::Error,
    },

    /// git-annex could not be run.
    #[error("git-annex is not available: {0}")]
    AnnexUnavailable(String),

    /// The installed git-annex is older than the minimum version.
    #[error("git-annex {found} is older than the minimum {minimum}")]
    AnnexTooOld {
        /// The installed version.
        found: String,
        /// The minimum supported version.
        minimum: String,
    },

    /// A record file is malformed in a way that stops the command.
    #[error("{path}: {message}")]
    Record {
        /// The record's path relative to the repository root.
        path: String,
        /// What is wrong with it.
        message: String,
    },

    /// The request cannot be carried out as given. The message says why.
    #[error("{0}")]
    Invalid(String),
}

impl Error {
    /// The error and its causes on one line, joined by `: `.
    pub(crate) fn chain(&self) -> String {
        let mut text = self.to_string();
        let mut cause = std::error::Error::source(self);
        while let Some(error) = cause {
            text.push_str(": ");
            text.push_str(&error.to_string());
            cause = error.source();
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chain_ends_with_the_cause() {
        let error = Error::Read {
            path: PathBuf::from("epistem/r.md"),
            source: io::Error::other("disk on fire"),
        };
        assert_eq!(error.chain(), "cannot read epistem/r.md: disk on fire");
        assert_eq!(Error::Invalid("no".to_owned()).chain(), "no");
    }
}
