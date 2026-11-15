//! epistem: a store of project knowledge written by and for coding agents.
//!
//! A store is a directory of records in a git repository. Each record is a Markdown file
//! with TOML front matter that states one claim, the evidence for it (stems, each with
//! one provenance), and a writer-assigned confidence. Evidence that cannot be kept as
//! text is an artifact in git-annex. The design is in `documentation/design.md`.
//!
//! The library holds the logic so that the binary stays thin. Its public API is the
//! command line: [`Cli`] and [`run`].

mod annex;
mod artifact;
mod assess;
mod budget;
mod check;
mod cli;
mod date;
mod edit;
mod error;
mod git;
mod hook;
mod index;
mod init;
mod new;
mod provenance;
mod record;
mod report;
mod secrets;
mod show;
mod spelling;
mod staged;
mod state;
mod stem;
mod store;

pub use cli::{Cli, run};
pub use error::Error;
