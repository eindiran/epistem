//! What every test uses: a throwaway repository, the commands run in it, and the
//! text of the records and stems that tests write by hand.

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use tempfile::TempDir;

/// The date the tests run on, so that expiry does not depend on the calendar.
pub(crate) const TODAY: &str = "2026-11-14";

/// The variables `git rev-parse --local-env-vars` lists. git sets some of them for the
/// hooks of a commit, and a test run from such a hook would otherwise pass them on to
/// the git commands it runs in its own repositories.
const GIT_LOCAL_ENV: [&str; 15] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_CONFIG",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
    "GIT_OBJECT_DIRECTORY",
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_GRAFT_FILE",
    "GIT_INDEX_FILE",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_REPLACE_REF_BASE",
    "GIT_PREFIX",
    "GIT_SHALLOW_FILE",
    "GIT_COMMON_DIR",
];

/// Settings in a user's git configuration that change what `git grep` prints.
pub(crate) const GREP_CONFIG: &str =
    "[color]\n\tui = always\n\tgrep = always\n[grep]\n\tlineNumber = true\n\tcolumn = true\n";

/// What a finished `epistem` run printed and how it exited.
#[derive(Debug)]
pub(crate) struct Run {
    pub(crate) code: i32,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

impl Run {
    /// The check names in the output of `epistem check`, one per finding.
    pub(crate) fn checks(&self) -> Vec<&str> {
        self.stdout
            .lines()
            .filter_map(|line| {
                line.strip_suffix(']')?
                    .rsplit_once(" [")
                    .map(|(_, check)| check)
            })
            .collect()
    }

    pub(crate) fn last_line(&self) -> &str {
        self.stdout.lines().last().unwrap_or_default()
    }
}

/// A git repository in a temporary directory.
pub(crate) struct Repo {
    pub(crate) temp: TempDir,
    pub(crate) root: PathBuf,
    /// Overrides `PATH` for `epistem` runs when set.
    pub(crate) path: Option<String>,
    pub(crate) today: String,
}

/// Lets the owner write every directory under `dir`. A directory that cannot be written
/// cannot be emptied.
fn make_writable(dir: &Path) {
    let Ok(metadata) = fs::symlink_metadata(dir) else {
        return;
    };
    if !metadata.is_dir() {
        return;
    }
    let mut permissions = metadata.permissions();
    permissions.set_mode(permissions.mode() | 0o700);
    // What cannot be changed is left where it is, as it was before.
    let _ = fs::set_permissions(dir, permissions);
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        make_writable(&entry.path());
    }
}

impl Drop for Repo {
    /// git-annex takes write permission from the directories of its objects, and the
    /// temporary directory would stay behind with them in it.
    fn drop(&mut self) {
        make_writable(self.temp.path());
    }
}

impl Repo {
    pub(crate) fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        // git reports the work tree by its real path, and the temporary directory is
        // behind a symbolic link on macOS.
        let base = temp.path().canonicalize().unwrap();
        fs::create_dir(base.join("home")).unwrap();
        fs::write(
            base.join("gitconfig"),
            "[user]\n\tname = Test\n\temail = test@example.invalid\n",
        )
        .unwrap();
        let root = base.join("repo");
        fs::create_dir(&root).unwrap();
        let repo = Self {
            temp,
            root,
            path: None,
            today: TODAY.to_owned(),
        };
        repo.git(&["init", "--quiet", "--initial-branch=main"]);
        repo
    }

    pub(crate) fn base(&self) -> PathBuf {
        self.temp.path().canonicalize().unwrap()
    }

    /// Adds `settings` to the git configuration that stands in for the user's.
    pub(crate) fn user_config(&self, settings: &str) {
        let path = self.base().join("gitconfig");
        let mut config = fs::read_to_string(&path).unwrap();
        config.push_str(settings);
        fs::write(path, config).unwrap();
    }

    pub(crate) fn isolate(&self, command: &mut Command) {
        for name in GIT_LOCAL_ENV {
            command.env_remove(name);
        }
        // What the person who runs the tests has set for their own work: a trace of
        // every git command, a directory of hook templates, a time to wait for a lock.
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("GIT_TRACE") {
                command.env_remove(name);
            }
        }
        command
            .env_remove("GIT_TEMPLATE_DIR")
            .env_remove("EPISTEM_LOCK_TIMEOUT")
            .env("HOME", self.base().join("home"))
            // Where git looks for a user's ignore and attributes files.
            .env("XDG_CONFIG_HOME", self.base().join("home/.config"))
            // git does not look for a repository above the test's directory.
            .env("GIT_CEILING_DIRECTORIES", self.base())
            .env("GIT_CONFIG_GLOBAL", self.base().join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("EPISTEM_TODAY", &self.today);
    }

    /// Makes an empty store without git-annex, which only artifacts need. `epistem
    /// init` sets git-annex up as well, and its filter and hook then run in every
    /// later git command of the test.
    #[track_caller]
    pub(crate) fn store(&self) {
        fs::create_dir(self.root.join("epistem")).unwrap();
        self.ok(&["index"]);
    }

    /// Runs git in the repository and returns its standard output. Panics on failure.
    #[track_caller]
    pub(crate) fn git(&self, args: &[&str]) -> String {
        let mut command = Command::new("git");
        command.arg("-C").arg(&self.root).args(args);
        self.isolate(&mut command);
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }

    pub(crate) fn epistem_in(&self, dir: &Path, args: &[&str]) -> Run {
        self.run_epistem(dir, args, &[])
    }

    /// Runs `epistem` in the repository with more environment variables set.
    pub(crate) fn epistem_with(&self, args: &[&str], variables: &[(&str, &str)]) -> Run {
        self.run_epistem(&self.root, args, variables)
    }

    pub(crate) fn run_epistem(&self, dir: &Path, args: &[&str], variables: &[(&str, &str)]) -> Run {
        let mut command = Command::new(env!("CARGO_BIN_EXE_epistem"));
        command.current_dir(dir).args(args);
        self.isolate(&mut command);
        if let Some(path) = &self.path {
            command.env("PATH", path);
        }
        command.envs(variables.iter().copied());
        let output = command.output().unwrap();
        Run {
            code: output.status.code().unwrap(),
            stdout: String::from_utf8(output.stdout).unwrap(),
            stderr: String::from_utf8(output.stderr).unwrap(),
        }
    }

    pub(crate) fn epistem(&self, args: &[&str]) -> Run {
        self.epistem_in(&self.root, args)
    }

    /// Runs `epistem` in `dir` with `input` on standard input, as an agent harness runs
    /// a hook.
    pub(crate) fn epistem_fed(&self, dir: &Path, args: &[&str], input: impl AsRef<[u8]>) -> Run {
        let mut command = Command::new(env!("CARGO_BIN_EXE_epistem"));
        command
            .current_dir(dir)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        self.isolate(&mut command);
        let mut child = command.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_ref())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        Run {
            code: output.status.code().unwrap(),
            stdout: String::from_utf8(output.stdout).unwrap(),
            stderr: String::from_utf8(output.stderr).unwrap(),
        }
    }

    /// Runs `git commit` with the built `epistem` first on `PATH`, where a hook finds it.
    /// Returns whether the commit was made and everything git and its hooks printed.
    pub(crate) fn commit(&self, args: &[&str]) -> (bool, String) {
        let binary_dir = Path::new(env!("CARGO_BIN_EXE_epistem")).parent().unwrap();
        let path = format!(
            "{}:{}",
            binary_dir.display(),
            std::env::var("PATH").unwrap()
        );
        let mut command = Command::new("git");
        command
            .arg("-C")
            .arg(&self.root)
            .args(["commit", "--quiet"])
            .args(args)
            .env("PATH", path);
        self.isolate(&mut command);
        let output = command.output().unwrap();
        let printed = [output.stdout, output.stderr].concat();
        (output.status.success(), String::from_utf8(printed).unwrap())
    }

    /// Runs `epistem` and requires it to exit with 0.
    #[track_caller]
    pub(crate) fn ok(&self, args: &[&str]) -> Run {
        let run = self.epistem(args);
        assert_eq!(run.code, 0, "epistem {args:?}: {run:?}");
        run
    }

    #[track_caller]
    pub(crate) fn write(&self, path: &str, content: &str) {
        let full = self.root.join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, content).unwrap();
    }

    #[track_caller]
    pub(crate) fn read(&self, path: &str) -> String {
        fs::read_to_string(self.root.join(path)).unwrap()
    }

    #[track_caller]
    pub(crate) fn commit_all(&self, message: &str) {
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "--message", message]);
    }

    /// Writes a record and regenerates the index.
    #[track_caller]
    pub(crate) fn record(&self, id: &str, stems: &str) {
        self.write(
            &format!("epistem/{id}.md"),
            &record_text(id, "medium", stems),
        );
        self.ok(&["index"]);
    }

    /// Adds `bytes` as the artifact `capture.bin` of `record` and returns its key.
    #[track_caller]
    pub(crate) fn add_artifact(&self, record: &str, bytes: &[u8]) -> String {
        // An artifact is evidence for a record that exists.
        if !self.root.join(format!("epistem/{record}.md")).exists() {
            self.record(record, "");
        }
        let source = self.base().join("capture.bin");
        fs::write(&source, bytes).unwrap();
        let run = self.ok(&[
            "artifact",
            "add",
            source.to_str().unwrap(),
            "--record",
            record,
        ]);
        key_in(&run.stdout)
    }
}

pub(crate) fn record_text(id: &str, confidence: &str, stems: &str) -> String {
    format!(
        "+++\nid = \"{id}\"\ntopic = \"topic of {id}\"\nconfidence = \"{confidence}\"\nrecheck = \"Run the recheck.\"\n{stems}+++\n\nThe claim of {id}.\n\nThe reason for the confidence.\n"
    )
}

pub(crate) fn command_stem(output: &str, expires: &str) -> String {
    format!(
        "\n[[stem]]\nprovenance = \"command\"\nrun = \"paylane limits\"\noutput = \"{output}\"\nobserved = \"2026-11-01\"\nexpires = \"{expires}\"\n"
    )
}

pub(crate) fn source_stem(path: &str, quote: &str) -> String {
    format!("\n[[stem]]\nprovenance = \"source\"\npath = \"{path}\"\nquote = \"{quote}\"\n")
}

pub(crate) fn artifact_stem(artifact: &str, key: &str) -> String {
    format!(
        "\n[[stem]]\nprovenance = \"measurement\"\ninstrument = \"logic analyzer\"\nmethod = \"one capture\"\nvalue = \"50\"\nuncertainty = \"none, a count\"\nsamples = 1\nby = \"agent\"\nobserved = \"2026-11-14\"\nartifact = \"{artifact}\"\nkey = \"{key}\"\n"
    )
}

/// The key printed by `epistem artifact add`.
pub(crate) fn key_in(stdout: &str) -> String {
    let line = stdout
        .lines()
        .find(|line| line.starts_with("key = "))
        .unwrap();
    line.trim_start_matches("key = ")
        .trim_matches('"')
        .to_owned()
}

pub(crate) const ARTIFACT: &str = ".artifacts/sleep-current/capture.bin";
pub(crate) const ARTIFACT_PATH: &str = "epistem/.artifacts/sleep-current/capture.bin";

/// `make test` runs from the hook of a commit, which gets these variables from git.
/// A store with one committed record, and that record's text.
pub(crate) fn committed_store() -> (Repo, String) {
    let repo = Repo::new();
    repo.store();
    repo.record("batch-limit", &command_stem("batch: 100", "2026-12-01"));
    repo.commit_all("add the record");
    let text = repo.read("epistem/batch-limit.md");
    (repo, text)
}

/// The line that follows a change of evidence in a record that has a confidence.
pub(crate) fn judge_again(id: &str) -> String {
    format!(
        "Judge the confidence against the stems, then run `epistem assess {id}`, with `--confidence <level>` when the value changes.\n"
    )
}

/// A store with one complete record `r` and no stems, not yet committed.
#[track_caller]
pub(crate) fn store_with_r() -> Repo {
    let repo = Repo::new();
    repo.store();
    repo.ok(&[
        "new",
        "r",
        "--topic",
        "a topic",
        "--confidence",
        "low",
        "--recheck",
        "c",
        "--claim",
        "C.",
    ]);
    repo
}

/// [`store_with_r`] with git-annex set up, which a test that adds an artifact needs.
#[track_caller]
pub(crate) fn annexed_store_with_r() -> Repo {
    let repo = store_with_r();
    repo.ok(&["init"]);
    repo
}

/// A text of `count` lines.
pub(crate) fn lines(count: usize) -> String {
    let lines: Vec<String> = (1..=count).map(|n| format!("line {n}")).collect();
    lines.join("\n") + "\n"
}

#[test]
fn the_tests_drop_every_variable_that_ties_git_to_a_repository() {
    let repo = Repo::new();
    let reported = repo.git(&["rev-parse", "--local-env-vars"]);
    let missing: Vec<&str> = reported
        .lines()
        .filter(|name| !GIT_LOCAL_ENV.contains(name))
        .collect();
    assert_eq!(missing, Vec::<&str>::new());
}
