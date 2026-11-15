//! The error type returned by every command.

use std::io;
use std::path::PathBuf;

/// A failure that stops a command. Findings of `epistem check` are not errors of this
/// type: they are printed, and the exit code reports them.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("{} is not inside a git work tree", .0.display())]
    NotARepository(PathBuf),

    #[error("cannot read {}", .path.display())]
    Read { path: PathBuf, source: io::Error },

    #[error("cannot write {}", .path.display())]
    Write { path: PathBuf, source: io::Error },

    #[error("cannot write output")]
    Output(#[source] io::Error),

    #[error("cannot run `{program}`")]
    Spawn { program: String, source: io::Error },

    #[error("`{command}` failed: {detail}")]
    Command { command: String, detail: String },

    #[error("unexpected output from `{command}`")]
    AnnexOutput {
        command: String,
        source: serde_json::Error,
    },

    #[error("git-annex is not available: {0}")]
    AnnexUnavailable(String),

    #[error("git-annex {found} is older than the minimum {minimum}")]
    AnnexTooOld { found: String, minimum: String },

    #[error("{path}: {message}")]
    Record {
        /// The record's path relative to the repository root.
        path: String,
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
