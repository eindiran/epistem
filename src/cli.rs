//! The command line: argument definitions and dispatch to each command.

use std::io::{self, IsTerminal, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use clap::{Args, Parser, Subcommand};

use crate::artifact;
use crate::check;
use crate::date;
use crate::error::Error;
use crate::hook;
use crate::index::{self, Outcome};
use crate::init;
use crate::new::{self, Draft};
use crate::provenance::Provenance;
use crate::record::Confidence;
use crate::report::{self, Format, Report};
use crate::show;
use crate::state::State;
use crate::store::{AGENTS_FILE, STORE_DIR, Store};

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
    ///
    /// In a repository without a store there is nothing to check, and the exit code is 0.
    Check(CheckArgs),
    /// Regenerate the block in AGENTS.md
    Index,
    /// Print one record with its computed state
    Show {
        /// The record id
        id: String,
    },
    /// List the records with their computed state
    List {
        /// Only the records in this state. Prints nothing when there are none
        #[arg(long, value_enum)]
        state: Option<State>,
    },
    /// Add or remove the git pre-commit hook that checks each commit
    Hook {
        #[command(subcommand)]
        command: HookCommand,
    },
    /// Add and fetch artifacts: evidence that cannot be kept as text
    Artifact {
        #[command(subcommand)]
        command: ArtifactCommand,
    },
}

#[derive(Debug, Args)]
struct CheckArgs {
    /// The revision to compare stems against for the confidence check [default: HEAD]
    #[arg(long, value_name = "REV")]
    base: Option<String>,
    /// Check what is staged for the commit: records, AGENTS.md, and the files that
    /// source stems cite are read from the git index and not from the work tree
    #[arg(long)]
    staged: bool,
    /// Fail on a warning as well as on an error
    #[arg(long)]
    strict: bool,
    /// How to print the findings
    #[arg(long, value_enum, default_value_t = Format::Text)]
    format: Format,
    /// Report the way an agent harness hook needs it: a failing run prints the findings
    /// on standard error and exits with 2, and a passing run prints nothing
    ///
    /// Reads the hook's JSON input from standard input. When it says a stop hook is
    /// already active, a failing run exits with 0, so the session can end.
    #[arg(long)]
    agent_hook: bool,
}

#[derive(Debug, Subcommand)]
enum HookCommand {
    /// Make the pre-commit hook run `epistem check --staged`, keeping what it runs now
    Install,
    /// Take `epistem check --staged` out of the pre-commit hook
    Remove,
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
/// The exit code is 0 unless `epistem check` fails: 1 when it found errors, or warnings
/// with `--strict`, and 2 for such a run with `--agent-hook`, which also prints on
/// standard error and may read standard input.
///
/// # Errors
///
/// Fails when the command cannot be carried out: the directory is not in a git work
/// tree, git or git-annex fails, a file cannot be read or written, or the arguments name
/// something that does not exist.
pub fn run(cli: &Cli) -> Result<ExitCode, Error> {
    let out = &mut io::stdout().lock();
    match &cli.command {
        Command::Check(args) if args.agent_hook => agent_hook(cli, args, &mut io::stderr().lock()),
        _ => execute(cli, out),
    }
}

fn discover(cli: &Cli) -> Result<Store, Error> {
    let start = match &cli.root {
        Some(dir) => dir.clone(),
        None => std::env::current_dir().map_err(|source| Error::Read {
            path: PathBuf::from("."),
            source,
        })?,
    };
    Store::discover(&start)
}

fn execute(cli: &Cli, out: &mut dyn Write) -> Result<ExitCode, Error> {
    let store = discover(cli)?;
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
        Command::Check(args) => return check(&store, args, out),
        Command::Index => {
            let message = match index::write(&store)? {
                Outcome::Written => format!("wrote the epistem block to {AGENTS_FILE}"),
                Outcome::Unchanged => format!("the epistem block in {AGENTS_FILE} is up to date"),
            };
            writeln!(out, "{message}").map_err(Error::Output)?;
        }
        Command::Show { id } => show::show(&store, id, date::today()?, out)?,
        Command::List { state } => show::list(&store, *state, date::today()?, out)?,
        Command::Hook {
            command: HookCommand::Install,
        } => hook::install(&store, out)?,
        Command::Hook {
            command: HookCommand::Remove,
        } => hook::remove(&store, out)?,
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

/// The findings of `epistem check` on `store`, or `None` when the repository has no
/// store.
fn findings(store: &Store, args: &CheckArgs) -> Result<Option<Vec<check::Finding>>, Error> {
    check::run(
        store,
        check::Options {
            today: date::today()?,
            base: args.base.as_deref(),
            staged: args.staged,
        },
    )
}

fn check(store: &Store, args: &CheckArgs, out: &mut dyn Write) -> Result<ExitCode, Error> {
    let Some(findings) = findings(store, args)? else {
        let text = match args.format {
            Format::Text => {
                format!("no epistem store here: there is no `{STORE_DIR}/` directory\n")
            }
            Format::Json => Report::new(&[]).render(Format::Json),
        };
        out.write_all(text.as_bytes()).map_err(Error::Output)?;
        return Ok(ExitCode::SUCCESS);
    };
    let report = Report::new(&findings);
    out.write_all(report.render(args.format).as_bytes())
        .map_err(Error::Output)?;
    Ok(if report.fails(args.strict) {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

/// How long to wait for the harness to finish writing the hook's input.
const HOOK_INPUT_WAIT: Duration = Duration::from_secs(2);

/// What the agent harness wrote to standard input, or `None` when it wrote nothing in
/// time or standard input is a terminal.
fn hook_input() -> Option<String> {
    if io::stdin().is_terminal() {
        return None;
    }
    let (sender, receiver) = mpsc::channel();
    // Not joined: a harness that leaves standard input open would otherwise hang the
    // hook, and the thread ends with the process.
    thread::spawn(move || {
        let mut input = String::new();
        if io::stdin().read_to_string(&mut input).is_ok() {
            // The receiver is gone when the wait ran out.
            let _ = sender.send(input);
        }
    });
    receiver.recv_timeout(HOOK_INPUT_WAIT).ok()
}

/// The last line of an agent-hook report that sends the agent back to work. Fixing one
/// finding can raise another: a corrected stem leaves the confidence to be judged again.
/// The harness does not hold the agent a second time, so the agent has to look itself.
const RECHECK_LINE: &str = "Fix these, then run `epistem check` again and fix what it reports before you finish: correcting a stem can raise a new finding.";

/// `epistem check --agent-hook`: a run that fails, or that cannot be carried out, prints
/// on `err` and exits with 2, which the harness feeds back to the model. Everything else
/// is silent, including a directory that is not in a repository, since a hook set for
/// every project also runs there.
fn agent_hook(cli: &Cli, args: &CheckArgs, err: &mut dyn Write) -> Result<ExitCode, Error> {
    let outcome = match discover(cli) {
        Err(Error::NotARepository(_)) => return Ok(ExitCode::SUCCESS),
        Err(error) => Err(error),
        Ok(store) => findings(&store, args),
    };
    // The text to print, and whether it is findings in a form that a line can follow.
    // JSON output stays one object.
    let (mut text, fixable) = match outcome {
        Ok(None) => return Ok(ExitCode::SUCCESS),
        Ok(Some(findings)) => {
            let report = Report::new(&findings);
            if !report.fails(args.strict) {
                return Ok(ExitCode::SUCCESS);
            }
            (report.render(args.format), args.format == Format::Text)
        }
        Err(error) => (format!("epistem: {}\n", error.chain()), false),
    };
    // The agent was already sent back once and the store still fails. Holding the
    // session open again would not fix a store the agent cannot fix.
    let already_held = hook_input().is_some_and(|input| report::stop_hook_active(&input));
    if fixable && !already_held {
        text.push_str(RECHECK_LINE);
        text.push('\n');
    }
    err.write_all(text.as_bytes()).map_err(Error::Output)?;
    Ok(if already_held {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(2)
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
}
