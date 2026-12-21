//! epistem: a store of project knowledge written by and for coding agents.
//!
//! The library holds the logic so that the binary stays thin. Its public API is the
//! command line: [`Cli`] and [`run`]. The record format is in `documentation/design.md`.

mod annex;
mod artifact;
mod assess;
mod budget;
mod check;
mod cli;
mod confidence;
mod config;
mod content;
mod date;
mod docs;
mod edit;
mod error;
mod finding;
mod git;
mod hook;
mod index;
mod init;
mod layout;
mod merge;
mod new;
mod pointers;
mod provenance;
mod record;
mod references;
mod remove;
mod rename;
mod report;
mod review;
mod revise;
mod secrets;
mod show;
mod spelling;
mod staged;
mod stale;
mod state;
mod stem;
mod store;

pub use cli::{Cli, run};
pub use error::Error;
