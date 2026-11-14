//! The command line: argument definitions and dispatch to each command.

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use crate::artifact;
use crate::check::{self, Severity};
use crate::date;
use crate::error::Error;
use crate::index::{self, Outcome};
use crate::init;
use crate::new::{self, Draft};
use crate::provenance::Provenance;
use crate::record::Confidence;
use crate::show;
use crate::store::{AGENTS_FILE, Store};

/// A store of project knowledge written by and for coding agents.
///
/// Records are Markdown files in `epistem/` at the repository root. Each states one
/// claim, its evidence (stems), and a confidence.
#[derive(Debug, Parser)]
#[command(name = "epistem", version)]
pub struct Cli {
    /// A directory inside the repository to work on [default: the current directory]
    #[arg(long, global = true, value_name = "DIR")]
    root: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Create the store: the directory, git-annex setup, and the AGENTS.md block
    Init,
    /// Create a record with the required fields for its stems
    ///
    /// Fields left empty have to be filled in before `epistem check` passes.
    New {
        /// The record id: lowercase letters and digits joined by hyphens
        id: String,
        /// What the record is about, in one line. It is the record's line in the index
        #[arg(long)]
        topic: String,
        /// How sure you are that the claim is true today
        #[arg(long, value_enum)]
        confidence: Option<Confidence>,
        /// A command or procedure that would confirm or refute the claim
        #[arg(long)]
        recheck: Option<String>,
        /// Add a stem of this provenance. Repeat for several stems; none makes a hypothesis
        #[arg(long = "stem", value_enum, value_name = "PROVENANCE")]
        stems: Vec<Provenance>,
    },
    /// Lint the store. Exits with 1 when there are errors
    Check {
        /// The revision to compare stems against for the confidence warning [default: HEAD]
        #[arg(long, value_name = "REV")]
        base: Option<String>,
    },
    /// Regenerate the block in AGENTS.md
    Index,
    /// Print one record with its computed state
    Show {
        /// The record id
        id: String,
    },
    /// List the records with their computed state
    List,
    /// Add and fetch artifacts: evidence that cannot be kept as text
    Artifact {
        #[command(subcommand)]
        command: ArtifactCommand,
    },
}

#[derive(Debug, Subcommand)]
enum ArtifactCommand {
    /// Annex a file under epistem/.artifacts/ and print its path and key
    Add {
        /// The file to add. It is copied unless it is already under epistem/.artifacts/
        file: PathBuf,
        /// The record the artifact is evidence for
        #[arg(long, value_name = "ID")]
        record: Option<String>,
    },
    /// Fetch an artifact's content from a git-annex remote and print its path
    Get {
        /// The artifact, as a stem cites it (`.artifacts/<record-id>/<file>`) or as a path
        path: PathBuf,
    },
}

/// Runs the command in `cli`, printing its results to standard output.
///
/// The exit code is 1 when `epistem check` found errors and 0 otherwise.
///
/// # Errors
///
/// Fails when the command cannot be carried out: the directory is not in a git work
/// tree, git or git-annex fails, a file cannot be read or written, or the arguments name
/// something that does not exist.
pub fn run(cli: &Cli) -> Result<ExitCode, Error> {
    execute(cli, &mut io::stdout().lock())
}

fn execute(cli: &Cli, out: &mut dyn Write) -> Result<ExitCode, Error> {
    let start = match &cli.root {
        Some(dir) => dir.clone(),
        None => std::env::current_dir().map_err(|source| Error::Read {
            path: PathBuf::from("."),
            source,
        })?,
    };
    let store = Store::discover(&start)?;
    match &cli.command {
        Command::Init => init::init(&store, out)?,
        Command::New {
            id,
            topic,
            confidence,
            recheck,
            stems,
        } => {
            let draft = Draft {
                id,
                topic,
                confidence: *confidence,
                recheck: recheck.as_deref(),
                stems,
            };
            let path = new::create(&store, &draft, date::today()?)?;
            writeln!(
                out,
                "created {path}\n\
                 Fill in the empty fields. In the body, state the claim in the first paragraph and\n\
                 the reason for the confidence after it. Then run `epistem index` and `epistem check`."
            )
            .map_err(Error::Output)?;
        }
        Command::Check { base } => return check(&store, base.as_deref(), out),
        Command::Index => {
            let message = match index::write(&store)? {
                Outcome::Written => format!("wrote the epistem block to {AGENTS_FILE}"),
                Outcome::Unchanged => format!("the epistem block in {AGENTS_FILE} is up to date"),
            };
            writeln!(out, "{message}").map_err(Error::Output)?;
        }
        Command::Show { id } => show::show(&store, id, date::today()?, out)?,
        Command::List => show::list(&store, date::today()?, out)?,
        Command::Artifact {
            command: ArtifactCommand::Add { file, record },
        } => {
            artifact::add(&store, file, record.as_deref(), out)?;
        }
        Command::Artifact {
            command: ArtifactCommand::Get { path },
        } => {
            artifact::get(&store, path, out)?;
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn counted(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

fn check(store: &Store, base: Option<&str>, out: &mut dyn Write) -> Result<ExitCode, Error> {
    let findings = check::run(store, date::today()?, base)?;
    let errors = findings
        .iter()
        .filter(|finding| finding.severity == Severity::Error)
        .count();
    for finding in &findings {
        writeln!(out, "{finding}").map_err(Error::Output)?;
    }
    writeln!(
        out,
        "{}, {}",
        counted(errors, "error"),
        counted(findings.len() - errors, "warning")
    )
    .map_err(Error::Output)?;
    Ok(if errors == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn the_argument_definitions_are_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn counts_are_pluralized() {
        assert_eq!(counted(0, "error"), "0 errors");
        assert_eq!(counted(1, "warning"), "1 warning");
        assert_eq!(counted(2, "error"), "2 errors");
    }
}
