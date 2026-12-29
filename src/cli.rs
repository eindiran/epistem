//! The command line: argument definitions and dispatch to each command.

use std::collections::BTreeMap;
use std::io::{self, IsTerminal, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use clap::{Args, Parser, Subcommand};

use crate::artifact;
use crate::assess;
use crate::check;
use crate::date;
use crate::error::Error;
use crate::finding::{Check, Severity};
use crate::git;
use crate::hook;
use crate::index;
use crate::init;
use crate::layout::{AGENTS_FILE, STORE_DIR};
use crate::merge::{self, Moved};
use crate::new::{self, Draft};
use crate::provenance::Provenance;
use crate::record::Confidence;
use crate::remove;
use crate::rename;
use crate::report::{self, Format, Report};
use crate::review;
use crate::revise::{self, Revision};
use crate::show::{self, Filter};
use crate::stale;
use crate::state::State;
use crate::stem::{self, Refresh};
use crate::store::Store;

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
    // No check enforces the two rules that the help of `new` and `stem add` states.
    // See epistem/live-run-record-misuse.md
    /// Create a record and list it in AGENTS.md
    ///
    /// A record states one claim. A second finding gets a second record, with its own
    /// evidence, confidence, and recheck.
    ///
    /// `--confidence`, `--recheck`, and `--claim` are required, so that the record is
    /// complete and the file does not have to be opened. `epistem stem add` then adds
    /// evidence to it. `--draft` writes a skeleton to fill in by hand.
    New {
        /// The record id: lowercase letters and digits joined by hyphens
        id: String,
        /// What the record is about, in one line. It is the record's line in the index
        #[arg(long, allow_hyphen_values = true)]
        topic: String,
        /// How sure you are that the claim is true today
        #[arg(long, value_enum, required_unless_present = "draft")]
        confidence: Option<Confidence>,
        /// A command or procedure that would confirm or refute the claim
        #[arg(long, required_unless_present = "draft", allow_hyphen_values = true)]
        recheck: Option<String>,
        /// With `--draft`, add a stem of this provenance with empty fields. Repeat for
        /// several stems. `epistem stem add` writes a filled-in stem
        #[arg(
            long = "stem",
            value_enum,
            value_name = "PROVENANCE",
            requires = "draft"
        )]
        stems: Vec<Provenance>,
        /// The one claim the record states, written as the first paragraph of the body.
        /// A second finding gets a second record
        #[arg(long, required_unless_present = "draft", allow_hyphen_values = true)]
        claim: Option<String>,
        /// The reason for the confidence: the paragraph after the claim
        #[arg(long, requires = "claim", allow_hyphen_values = true)]
        reason: Option<String>,
        /// Write a skeleton to fill in by hand: fields that are not given are left
        /// empty, and `epistem check` reports each one until it is filled in
        #[arg(long)]
        draft: bool,
    },
    /// Add evidence to a record, or recheck it, without writing TOML
    Stem {
        #[command(subcommand)]
        command: StemCommand,
    },
    /// Record that the confidence was judged against the stems today
    ///
    /// Sets `assessed` to today and `judged` to a digest of the stems, so that a second
    /// judgment on one day shows. This is what `epistem check` asks for after a
    /// record's stems changed.
    Assess {
        /// The record id
        id: String,
        /// The confidence, when the judgment changes it
        #[arg(long, value_enum)]
        confidence: Option<Confidence>,
    },
    /// Change the topic, the recheck, the claim, or the reason of a record
    ///
    /// The claim is every paragraph of the body but the last, and the reason is the last
    /// one. An option that is not given leaves its part as it is. Nothing is written
    /// when the record would then fail `epistem check`.
    Revise {
        /// The record id
        id: String,
        /// What the record is about, in one line. It is the record's line in the index
        #[arg(long, allow_hyphen_values = true)]
        topic: Option<String>,
        /// A command or procedure that would confirm or refute the claim
        #[arg(long, allow_hyphen_values = true)]
        recheck: Option<String>,
        /// The one claim the record states
        #[arg(long, allow_hyphen_values = true)]
        claim: Option<String>,
        /// The reason for the confidence
        #[arg(long, allow_hyphen_values = true)]
        reason: Option<String>,
    },
    /// Remove a record from the store and from AGENTS.md
    ///
    /// A record that another record cites in a `record` stem is not removed: take that
    /// stem out first, or merge the record. Pointers to the record in other records and
    /// in tracked files are listed and left for you to take out.
    Remove {
        /// The record id
        id: String,
    },
    /// Give a record another id
    ///
    /// Renames the file and rewrites what names the record: its `id` field, the `record`
    /// stems of other records, and the pointers `epistem/<id>.md` in records and in
    /// tracked files. A pointer that `epistem check` takes for data, such as a name in a
    /// string or in a Markdown code block, stays. Artifacts stay where they are.
    Rename {
        /// The record id
        id: String,
        /// The new id: lowercase letters and digits joined by hyphens
        new_id: String,
    },
    /// Merge a record into another one that states the same finding
    ///
    /// The stems of the record are added to the other record, except those it already
    /// holds. Everything that named the record names the other one, and the record is
    /// removed. The body of the other record stays as it is, and the removed body is
    /// printed: state the one finding with `epistem revise`, then run `epistem assess`.
    ///
    /// Nothing is written when the merged record would fail `epistem check`, as when it
    /// is over its size limit. Then move only the stems that the one finding needs.
    Merge {
        /// The record to merge and remove
        id: String,
        /// The record that keeps the evidence
        #[arg(long, value_name = "ID")]
        into: String,
        /// Move only these stems, by number from 1 and joined by commas, or `none`. The
        /// other stems go with the removed record [default: every stem]
        #[arg(long, value_name = "N,N")]
        stems: Option<String>,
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
        /// Only the records that cite this file in a source stem or hold it as an
        /// artifact. Prints nothing when there are none
        #[arg(long, value_name = "PATH")]
        cites: Option<PathBuf>,
        /// Only the records with a reason to read them again, each reason on a line of
        /// its own: stale or unchecked evidence, low confidence, nothing that points to
        /// the record, evidence that another record holds too, or a topic and claim that
        /// read like another record's. Changes nothing
        #[arg(long, conflicts_with_all = ["state", "cites"])]
        review: bool,
        /// Only the stale stems, each with the command line that rechecks it: an expired
        /// stem, and a `source` stem that no longer matches what it cites. epistem runs
        /// none of the commands
        #[arg(long, conflicts_with_all = ["state", "cites", "review"])]
        stale: bool,
        /// With `--stale`, also the stems that expire within this many days
        #[arg(long, value_name = "DAYS", requires = "stale")]
        within: Option<u32>,
        /// With `--stale`, also the stems that have no `expires` and are compared with
        /// no file, so that nothing ever reports them: most document and measurement
        /// stems
        #[arg(long, requires = "stale")]
        undated: bool,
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
    /// The revision to compare stems and doc sizes against [default: HEAD]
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
enum StemCommand {
    /// Add a stem to a record from name=value fields
    ///
    /// `observed` is today and `expires` is 30 days later unless given, where the
    /// provenance needs them. Nothing is written when a required field is missing.
    ///
    /// A source stem takes `lines=<n>` or `lines=<n>-<m>`, which quotes those lines of
    /// the file at `path`, and `sha256=auto`, which computes the file's digest.
    /// `absent=<text>` says that the file does not have the text, and `epistem check`
    /// reports the stem once it does.
    ///
    /// With `rev=<commit>`, a source stem reads the file as that commit has it, and
    /// without `path` it quotes the commit's message. Such a stem cannot go stale.
    ///
    /// A document stem takes `reading=` in place of `quote=` for what was read from a
    /// figure, such as the connections in a schematic, and `url=` for where the
    /// document was downloaded. A datasheet, schematic, manual, or standard is also
    /// stored: download it and run `epistem artifact add <file> --record <id> --stem
    /// <n>`. epistem downloads nothing.
    ///
    /// A command stem reads the command's output from standard input unless `output=`
    /// is given, as in `git --version | epistem stem add <id> command run="git
    /// --version"`. epistem does not run the command. Whitespace at the end of a line
    /// of the output is not recorded.
    ///
    /// `run` is the exact command line that printed the output, written so that it can
    /// be run again: nothing shortened, and no description in its place. One command
    /// line can be as long as it has to be. A procedure of several commands goes in a
    /// committed script, and `run` is the command that runs the script.
    Add {
        /// The record id
        id: String,
        /// Where the evidence came from
        #[arg(value_enum)]
        provenance: Provenance,
        /// The stem's fields
        #[arg(value_name = "NAME=VALUE")]
        fields: Vec<String>,
    },
    /// Recheck a stem against what is true now
    ///
    /// For a command stem, run the command in the stem's `run` field again, as it is
    /// written there, and pipe its output in. Output that is the same moves `observed`
    /// and `expires` forward, and `assessed` when the record has it. Output that differs
    /// is shown and is recorded only with `--accept`.
    ///
    /// For a source stem, `lines=<n>-<m>` quotes those lines of the file again. Without
    /// it, the command says whether the stem still matches the file. `path=<file>` cites
    /// a file that moved where it is now, when the quote is there.
    ///
    /// A message, post, or document stem is read again by you: give `quote=<text>`, or
    /// `reading=<text>`, as the source says it now, and a measurement stem
    /// `value=<value>`. The same text moves the dates, and a text that differs is
    /// recorded only with `--accept`. Evidence that cannot change, such as a report of a
    /// past event, takes a later date instead: `epistem stem set <id> <n> expires=<date>`.
    ///
    /// Exits with 1 when the evidence differs and nothing was recorded.
    Refresh {
        /// The record id
        id: String,
        /// The stem's number, from 1, which a record with one command or source stem
        /// does not need for that stem, then `lines=<n>-<m>` or `path=<file>` for a
        /// source stem, or `quote=`, `reading=`, or `value=` for a stem you read again
        #[arg(value_name = "N|NAME=VALUE")]
        selectors: Vec<String>,
        /// Record evidence that differs from what the stem holds
        #[arg(long)]
        accept: bool,
        /// Compare and report, and write nothing: not the dates either. Exits with 1
        /// when the evidence differs
        #[arg(long, conflicts_with = "accept")]
        dry_run: bool,
    },
    /// Set fields of a stem where it stands
    ///
    /// For what a recheck does not cover: a `run` that was written wrong, an `expires`
    /// for evidence that cannot change, a `url` that moved. The stem keeps its number.
    /// Nothing is written when the stem would then fail `epistem check`. To recheck
    /// evidence, use `epistem stem refresh`.
    Set {
        /// The record id
        id: String,
        /// The stem's number, from 1
        #[arg(value_name = "N")]
        number: usize,
        /// The fields to set
        #[arg(value_name = "NAME=VALUE", required = true)]
        fields: Vec<String>,
    },
    /// Remove a stem from a record
    ///
    /// The stems after it move up by one. `epistem show <id>` numbers the stems. An
    /// artifact that only this stem cited stays in the store.
    Remove {
        /// The record id
        id: String,
        /// The stem's number, from 1
        #[arg(value_name = "N")]
        number: usize,
    },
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
    ///
    /// A file that several records cite is stored once. Name the stored file, as in
    /// `epistem artifact add epistem/.artifacts/<record>/<file> --record <other> --stem
    /// <n>`, and its path and key are written into that stem of the other record.
    Add {
        /// The file to add. It is copied unless it is already under epistem/.artifacts/
        file: PathBuf,
        /// The record the artifact is evidence for, or the record that cites a file
        /// which is already stored
        #[arg(long, value_name = "ID")]
        record: Option<String>,
        /// Write the artifact's path and key into this stem of the record, counted from 1
        #[arg(long, value_name = "N")]
        stem: Option<usize>,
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
        Some(dir) => {
            git::work_on(dir)?;
            dir.clone()
        }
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
            claim,
            reason,
            draft,
        } => {
            let record = Draft {
                id,
                topic,
                confidence: *confidence,
                recheck: recheck.as_deref(),
                stems,
                claim: claim.as_deref(),
                reason: reason.as_deref(),
            };
            new::new(&store, &record, *draft, date::today()?, out)?;
        }
        Command::Stem { command } => return stem_command(&store, command, out),
        Command::Assess { id, confidence } => {
            assess::assess(&store, id, *confidence, date::today()?, out)?;
        }
        Command::Revise {
            id,
            topic,
            recheck,
            claim,
            reason,
        } => {
            let revision = Revision {
                id,
                topic: topic.as_deref(),
                recheck: recheck.as_deref(),
                claim: claim.as_deref(),
                reason: reason.as_deref(),
            };
            revise::revise(&store, &revision, date::today()?, out)?;
        }
        Command::Remove { id } => remove::remove(&store, id, out)?,
        Command::Rename { id, new_id } => {
            rename::rename(&store, id, new_id, date::today()?, out)?;
        }
        Command::Merge { id, into, stems } => {
            let moved = match stems {
                Some(text) => Moved::parse(text)?,
                None => Moved::All,
            };
            merge::merge(&store, id, into, &moved, date::today()?, out)?;
        }
        Command::Check(args) => return check(&store, args, out),
        Command::Index => index::index(&store, out)?,
        Command::Show { id } => show::show(&store, id, date::today()?, out)?,
        Command::List { review: true, .. } => {
            review::review(&store, date::today()?, out)?;
        }
        Command::List {
            stale: true,
            within,
            undated,
            ..
        } => stale::stale(&store, *within, *undated, date::today()?, out)?,
        Command::List { state, cites, .. } => {
            let filter = Filter {
                state: *state,
                cites: cites.as_deref().map(|path| cited_paths(&store, path)),
            };
            show::list(&store, &filter, date::today()?, out)?;
        }
        Command::Hook {
            command: HookCommand::Install,
        } => hook::install(&store, out)?,
        Command::Hook {
            command: HookCommand::Remove,
        } => hook::remove(&store, out)?,
        Command::Artifact {
            command: ArtifactCommand::Add { file, record, stem },
        } => {
            artifact::add(&store, file, record.as_deref(), *stem, date::today()?, out)?;
        }
        Command::Artifact {
            command: ArtifactCommand::Get { path },
        } => {
            artifact::get(&store, path, out)?;
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// The exit code is 1 when a refresh found evidence that differs and recorded nothing.
fn stem_command(
    store: &Store,
    command: &StemCommand,
    out: &mut dyn Write,
) -> Result<ExitCode, Error> {
    let today = date::today()?;
    match command {
        StemCommand::Add {
            id,
            provenance,
            fields,
        } => stem::add(store, id, *provenance, fields, today, &mut piped_input, out)?,
        StemCommand::Refresh {
            id,
            selectors,
            accept,
            dry_run,
        } => {
            let (number, lines, given) = refresh_selectors(selectors)?;
            let request = Refresh {
                id,
                number,
                lines,
                given: &given,
                accept: *accept,
                dry_run: *dry_run,
            };
            if !stem::refresh(store, &request, today, &mut piped_input, out)? {
                return Ok(ExitCode::FAILURE);
            }
        }
        StemCommand::Set { id, number, fields } => {
            stem::set(store, id, *number, fields, today, out)?;
        }
        StemCommand::Remove { id, number } => stem::remove(store, id, *number, today, out)?,
    }
    Ok(ExitCode::SUCCESS)
}

/// Everything on standard input, or `None` when it is a terminal or holds nothing.
/// Fails when it cannot be read or is not text: output is recorded as it was printed,
/// and bytes that are not UTF-8 would be recorded as something else.
fn piped_input() -> Result<Option<String>, Error> {
    let mut stdin = io::stdin();
    if stdin.is_terminal() {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    stdin
        .read_to_end(&mut bytes)
        .map_err(|source| Error::Read {
            path: "standard input".into(),
            source,
        })?;
    if bytes.is_empty() {
        return Ok(None);
    }
    String::from_utf8(bytes).map(Some).map_err(|_| {
        Error::Invalid(
            "standard input is not UTF-8 text, so it cannot be recorded as it was printed: pipe it through a command that prints text, such as `xxd`"
                .to_owned(),
        )
    })
}

/// What the arguments of `epistem stem refresh` hold besides the record id.
type Selectors<'a> = (Option<usize>, Option<&'a str>, BTreeMap<String, String>);

/// The stem number, the `lines=` range, and what is given by name among the arguments of
/// `epistem stem refresh`.
fn refresh_selectors(selectors: &[String]) -> Result<Selectors<'_>, Error> {
    let mut number = None;
    let mut lines = None;
    let mut given = BTreeMap::new();
    for selector in selectors {
        let repeated = if let Some(range) = selector.strip_prefix("lines=") {
            lines.replace(range).is_some()
        } else if let Ok(parsed) = selector.parse() {
            number.replace(parsed).is_some()
        } else if let Some((name, value)) = selector.split_once('=')
            && stem::GIVEN.contains(&name)
        {
            if value.is_empty() {
                return Err(Error::Invalid(format!("`{selector}` has no value")));
            }
            given.insert(name.to_owned(), value.to_owned()).is_some()
        } else {
            return Err(Error::Invalid(format!(
                "`{selector}` is not a stem number, `lines=<n>-<m>`, `path=<file>`, or the evidence read again as `quote=`, `reading=`, or `value=`"
            )));
        };
        if repeated {
            return Err(Error::Invalid(format!("`{selector}` repeats an argument")));
        }
    }
    Ok((number, lines, given))
}

/// The ways a path given on the command line can name a file that a stem cites: as it
/// was typed, and relative to the repository root when it was typed relative to the
/// current directory or as an absolute path.
fn cited_paths(store: &Store, path: &std::path::Path) -> Vec<String> {
    let typed = path.to_string_lossy();
    let typed = typed.trim_prefix("./");
    let mut paths = vec![typed.trim_end_matches('/').to_owned()];
    // git reports the root with symbolic links resolved, so the current directory is
    // resolved the same way before the root is cut off.
    let from_here = std::env::current_dir()
        .and_then(std::fs::canonicalize)
        .map(|dir| dir.join(path));
    if let Ok(full) = from_here {
        let mut parts: Vec<std::path::Component> = Vec::new();
        for part in full.components() {
            match part {
                std::path::Component::ParentDir => {
                    parts.pop();
                }
                std::path::Component::CurDir => {}
                other => parts.push(other),
            }
        }
        let full: PathBuf = parts.iter().collect();
        if let Ok(relative) = full.strip_prefix(store.root()) {
            let relative = relative.to_string_lossy().into_owned();
            if !paths.contains(&relative) {
                paths.push(relative);
            }
        }
    }
    paths
}

fn outcome(store: &Store, args: &CheckArgs) -> Result<check::Outcome, Error> {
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
    let nothing_to_check = match outcome(store, args)? {
        check::Outcome::Checked(checked) => {
            let report = Report::new(&checked.findings, &checked.exempt);
            out.write_all(report.render(args.format).as_bytes())
                .map_err(Error::Output)?;
            return Ok(if report.fails(args.strict) {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            });
        }
        check::Outcome::NoStore => {
            format!("no epistem store here: there is no `{STORE_DIR}/` directory\n")
        }
        check::Outcome::NothingStaged => format!(
            "the index holds no store files, so no record is part of the commit: run `git add {STORE_DIR} {AGENTS_FILE}`\n"
        ),
    };
    let text = match args.format {
        Format::Text => nothing_to_check,
        Format::Json => Report::new(&[], &[]).render(Format::Json),
    };
    out.write_all(text.as_bytes()).map_err(Error::Output)?;
    Ok(ExitCode::SUCCESS)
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
        Ok(store) => outcome(&store, args),
    };
    // The text to print, and whether it is findings in a form that a line can follow.
    // JSON output stays one object.
    let (mut text, fixable) = match outcome {
        Ok(check::Outcome::NoStore | check::Outcome::NothingStaged) => {
            return Ok(ExitCode::SUCCESS);
        }
        Ok(check::Outcome::Checked(check::Checked { findings, exempt })) => {
            let report = Report::new(&findings, &exempt);
            if !report.fails(args.strict) {
                return Ok(ExitCode::SUCCESS);
            }
            // A git-annex that cannot be used is for the user to fix, and its finding
            // says so. A line that tells the agent to fix the findings would say the
            // opposite.
            let for_the_agent = findings.iter().any(|finding| {
                finding.check != Check::AnnexVersion
                    && (args.strict || finding.severity == Severity::Error)
            });
            (
                report.render(args.format),
                args.format == Format::Text && for_the_agent,
            )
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

    /// Splits a shell command line at each character of `separators` that is outside
    /// quotes. With `keep_quotes` the parts are as written, and without it the quotes are
    /// taken off, as a shell does to a word.
    fn split_outside_quotes(line: &str, separators: &[char], keep_quotes: bool) -> Vec<String> {
        let mut parts = vec![String::new()];
        let mut quote = None;
        for character in line.chars() {
            let part = parts.last_mut().expect("there is always a part");
            match quote {
                Some(open) if character == open => {
                    quote = None;
                    if keep_quotes {
                        part.push(character);
                    }
                }
                None if character == '"' || character == '\'' => {
                    quote = Some(character);
                    if keep_quotes {
                        part.push(character);
                    }
                }
                None if separators.contains(&character) => parts.push(String::new()),
                _ => part.push(character),
            }
        }
        parts
    }

    /// The `epistem` commands in a line of shell, which may pipe into one or chain it.
    fn commands_in(line: &str) -> Vec<String> {
        split_outside_quotes(line, &['|', '&', ';'], true)
            .iter()
            .map(|part| part.trim())
            .filter(|part| part.split_whitespace().next() == Some("epistem"))
            .map(str::to_owned)
            .collect()
    }

    /// The `epistem` command lines that a Markdown document shows, each with whether it
    /// is an example to run as it stands: a line of a `bash` or `sh` block, or the entry
    /// of a hook in a `yaml` or `json` block. A code span is not one, since it can name a
    /// command without its arguments.
    fn shown_commands(markdown: &str) -> Vec<(String, bool)> {
        let mut commands = Vec::new();
        let mut spans = |prose: &mut String| {
            // Every second piece between backticks is a code span.
            for span in prose.split('`').skip(1).step_by(2) {
                commands.extend(
                    commands_in(span)
                        .into_iter()
                        .map(|command| (command, false)),
                );
            }
            prose.clear();
        };
        let mut examples = Vec::new();
        let mut language = None;
        let mut block = String::new();
        let mut prose = String::new();
        for line in markdown.lines() {
            let text = line.trim_start();
            if let Some(opened) = text.strip_prefix("```") {
                if let Some(language) = language.take() {
                    let shell = block.replace("\\\n", " ");
                    for line in shell.lines() {
                        let hook_entry = line
                            .split_once("entry: ")
                            .or_else(|| line.split_once("\"command\": \""))
                            .map(|(_, entry)| entry.trim_end_matches(['"', ',']));
                        match (language, hook_entry) {
                            ("bash" | "sh", _) => examples.extend(commands_in(line)),
                            ("yaml" | "json", Some(entry)) => examples.extend(commands_in(entry)),
                            _ => {}
                        }
                    }
                    block.clear();
                } else {
                    spans(&mut prose);
                    language = Some(opened.trim());
                }
            } else if language.is_some() {
                block.push_str(line);
                block.push('\n');
            } else if text.is_empty() {
                spans(&mut prose);
            } else {
                // A code span can continue on the next line of its paragraph.
                prose.push_str(text);
                prose.push(' ');
            }
        }
        spans(&mut prose);
        commands.extend(examples.into_iter().map(|command| (command, true)));
        commands
    }

    /// `command` with a value in the place of each `<placeholder>`.
    fn filled_in(command: &str) -> String {
        let mut filled = String::new();
        let mut rest = command;
        while let Some((before, after)) = rest.split_once('<')
            && let Some((name, after)) = after.split_once('>')
        {
            filled.push_str(before);
            filled.push_str(match name {
                "n" => "1",
                "level" => "low",
                "provenance" => "command",
                _ => "x",
            });
            rest = after;
        }
        filled + rest
    }

    /// The commands that `markdown` shows and the command line does not take.
    fn not_taken(markdown: &str) -> Vec<String> {
        use clap::error::ErrorKind;
        shown_commands(markdown)
            .into_iter()
            // `epistem <command> --help` stands for every command.
            .filter(|(command, _)| !command.contains("<command>"))
            .filter(|(command, example)| {
                let words = split_outside_quotes(&filled_in(command), &[' '], false);
                let words = words.iter().filter(|word| !word.is_empty());
                match Cli::try_parse_from(words).map_err(|error| error.kind()) {
                    Ok(_) | Err(ErrorKind::DisplayHelp) => false,
                    Err(
                        ErrorKind::MissingRequiredArgument
                        | ErrorKind::MissingSubcommand
                        | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand,
                    ) => *example,
                    Err(_) => true,
                }
            })
            .map(|(command, _)| command)
            .collect()
    }

    #[test]
    fn a_command_that_the_command_line_does_not_take_is_found_in_a_doc() {
        let doc = "Run `epistem list --everything`, then `make limits |\nepistem stem refresh r --accpt`.\n\
                   `epistem new` and `epistem show <id>` are fine, and so is `epistem/config.toml`.\n\n\
                   ```bash\nepistem new r\nmake limits | epistem stem refresh r 2 \\\n    --force\n\
                   epistem check --staged || exit $?\nepistem revise r --claim \"A | B.\"\n```\n\n\
                   ```yaml\n      entry: epistem check --stagd\n```\n\n\
                   ```json\n  \"command\": \"epistem chek --agent-hook\",\n```\n";
        assert_eq!(
            not_taken(doc),
            [
                "epistem list --everything",
                "epistem stem refresh r --accpt",
                "epistem new r",
                "epistem stem refresh r 2      --force",
                "epistem check --stagd",
                "epistem chek --agent-hook",
            ]
        );
    }

    #[test]
    fn the_docs_show_commands_that_the_command_line_takes() {
        let docs = [
            ("README.md", include_str!("../README.md")),
            (
                "documentation/checks.md",
                include_str!("../documentation/checks.md"),
            ),
            (
                "documentation/design.md",
                include_str!("../documentation/design.md"),
            ),
            (
                "documentation/hooks.md",
                include_str!("../documentation/hooks.md"),
            ),
            ("agent/rule.md", include_str!("../agent/rule.md")),
            (
                "agent/skills/epistem/SKILL.md",
                include_str!("../agent/skills/epistem/SKILL.md"),
            ),
            (
                "agent/skills/epistemizer/SKILL.md",
                include_str!("../agent/skills/epistemizer/SKILL.md"),
            ),
            (
                "agent/skills/epistem-cleanup/SKILL.md",
                include_str!("../agent/skills/epistem-cleanup/SKILL.md"),
            ),
            (
                "agent/skills/epistem-to-global/SKILL.md",
                include_str!("../agent/skills/epistem-to-global/SKILL.md"),
            ),
            (
                "agent/skills/epistem-to-repo/SKILL.md",
                include_str!("../agent/skills/epistem-to-repo/SKILL.md"),
            ),
            ("src/agents_block.md", include_str!("agents_block.md")),
        ];
        let mut shown = 0;
        for (name, text) in docs {
            assert_eq!(not_taken(text), [] as [&str; 0], "{name}");
            shown += shown_commands(text).len();
        }
        // Fewer would mean that the commands are no longer found in the docs.
        assert!(shown >= 100, "{shown} commands");
    }
}
