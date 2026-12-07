//! End-to-end tests: run the built `epistem` binary against throwaway git repositories.
//!
//! Each test gets its own temporary directory holding a repository, a home directory, and
//! a git configuration file, so the tests do not read the user's git settings. They need
//! `git` and a git-annex of at least the minimum version on `PATH`, and `bash` for the
//! measurement script.

#![cfg(unix)]

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use tempfile::TempDir;

/// The date the tests run on, so that expiry does not depend on the calendar.
const TODAY: &str = "2026-11-14";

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
const GREP_CONFIG: &str =
    "[color]\n\tui = always\n\tgrep = always\n[grep]\n\tlineNumber = true\n\tcolumn = true\n";

/// What a finished `epistem` run printed and how it exited.
#[derive(Debug)]
struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

impl Run {
    /// The check names in the output of `epistem check`, one per finding.
    fn checks(&self) -> Vec<&str> {
        self.stdout
            .lines()
            .filter_map(|line| {
                line.strip_suffix(']')?
                    .rsplit_once(" [")
                    .map(|(_, check)| check)
            })
            .collect()
    }

    fn last_line(&self) -> &str {
        self.stdout.lines().last().unwrap_or_default()
    }
}

/// A git repository in a temporary directory.
struct Repo {
    temp: TempDir,
    root: PathBuf,
    /// Overrides `PATH` for `epistem` runs when set.
    path: Option<String>,
    today: String,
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
    fn new() -> Self {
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

    fn base(&self) -> PathBuf {
        self.temp.path().canonicalize().unwrap()
    }

    /// Adds `settings` to the git configuration that stands in for the user's.
    fn user_config(&self, settings: &str) {
        let path = self.base().join("gitconfig");
        let mut config = fs::read_to_string(&path).unwrap();
        config.push_str(settings);
        fs::write(path, config).unwrap();
    }

    fn isolate(&self, command: &mut Command) {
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
    fn store(&self) {
        fs::create_dir(self.root.join("epistem")).unwrap();
        self.ok(&["index"]);
    }

    /// Runs git in the repository and returns its standard output. Panics on failure.
    #[track_caller]
    fn git(&self, args: &[&str]) -> String {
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

    fn epistem_in(&self, dir: &Path, args: &[&str]) -> Run {
        self.run_epistem(dir, args, &[])
    }

    /// Runs `epistem` in the repository with more environment variables set.
    fn epistem_with(&self, args: &[&str], variables: &[(&str, &str)]) -> Run {
        self.run_epistem(&self.root, args, variables)
    }

    fn run_epistem(&self, dir: &Path, args: &[&str], variables: &[(&str, &str)]) -> Run {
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

    fn epistem(&self, args: &[&str]) -> Run {
        self.epistem_in(&self.root, args)
    }

    /// Runs `epistem` in `dir` with `input` on standard input, as an agent harness runs
    /// a hook.
    fn epistem_fed(&self, dir: &Path, args: &[&str], input: impl AsRef<[u8]>) -> Run {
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
    fn commit(&self, args: &[&str]) -> (bool, String) {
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
    fn ok(&self, args: &[&str]) -> Run {
        let run = self.epistem(args);
        assert_eq!(run.code, 0, "epistem {args:?}: {run:?}");
        run
    }

    #[track_caller]
    fn write(&self, path: &str, content: &str) {
        let full = self.root.join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, content).unwrap();
    }

    #[track_caller]
    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.root.join(path)).unwrap()
    }

    #[track_caller]
    fn commit_all(&self, message: &str) {
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "--message", message]);
    }

    /// Writes a record and regenerates the index.
    #[track_caller]
    fn record(&self, id: &str, stems: &str) {
        self.write(
            &format!("epistem/{id}.md"),
            &record_text(id, "medium", stems),
        );
        self.ok(&["index"]);
    }

    /// Adds `bytes` as the artifact `capture.bin` of `record` and returns its key.
    #[track_caller]
    fn add_artifact(&self, record: &str, bytes: &[u8]) -> String {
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

fn record_text(id: &str, confidence: &str, stems: &str) -> String {
    format!(
        "+++\nid = \"{id}\"\ntopic = \"topic of {id}\"\nconfidence = \"{confidence}\"\nrecheck = \"Run the recheck.\"\n{stems}+++\n\nThe claim of {id}.\n\nThe reason for the confidence.\n"
    )
}

fn command_stem(output: &str, expires: &str) -> String {
    format!(
        "\n[[stem]]\nprovenance = \"command\"\nrun = \"paylane limits\"\noutput = \"{output}\"\nobserved = \"2026-11-01\"\nexpires = \"{expires}\"\n"
    )
}

fn source_stem(path: &str, quote: &str) -> String {
    format!("\n[[stem]]\nprovenance = \"source\"\npath = \"{path}\"\nquote = \"{quote}\"\n")
}

fn artifact_stem(artifact: &str, key: &str) -> String {
    format!(
        "\n[[stem]]\nprovenance = \"measurement\"\ninstrument = \"logic analyzer\"\nmethod = \"one capture\"\nvalue = \"50\"\nuncertainty = \"none, a count\"\nsamples = 1\nby = \"agent\"\nobserved = \"2026-11-14\"\nartifact = \"{artifact}\"\nkey = \"{key}\"\n"
    )
}

/// The key printed by `epistem artifact add`.
fn key_in(stdout: &str) -> String {
    let line = stdout
        .lines()
        .find(|line| line.starts_with("key = "))
        .unwrap();
    line.trim_start_matches("key = ")
        .trim_matches('"')
        .to_owned()
}

const ARTIFACT: &str = ".artifacts/sleep-current/capture.bin";
const ARTIFACT_PATH: &str = "epistem/.artifacts/sleep-current/capture.bin";

/// Runs `init` and `new` in a repository that already has an `AGENTS.md`, checking what
/// each one leaves behind.
fn init_and_draft(repo: &Repo) {
    repo.write("AGENTS.md", "# Agents\n\nBuild with make.\n");

    let init = repo.ok(&["init"]);
    assert!(init.stdout.contains("initialized git-annex"), "{init:?}");
    assert!(repo.root.join("epistem").is_dir());
    assert_eq!(
        repo.git(&["annex", "config", "--get", "annex.dotfiles"])
            .trim(),
        "true"
    );
    let agents = repo.read("AGENTS.md");
    assert!(agents.starts_with("# Agents\n\nBuild with make.\n\n<!-- epistem:begin -->\n"));
    assert!(agents.ends_with("<!-- epistem:end -->\n"));
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    let new = repo.ok(&[
        "new",
        "sleep-current",
        "--topic",
        "sleep current of the rev B board",
        "--draft",
        "--stem",
        "measurement",
        "--stem",
        "source",
    ]);
    assert!(
        new.stdout.starts_with("created epistem/sleep-current.md\n"),
        "{new:?}"
    );
    let unfilled = repo.epistem(&["check"]);
    assert_eq!(unfilled.code, 1, "{unfilled:?}");
    assert!(unfilled.checks().contains(&"stem-field"), "{unfilled:?}");
    assert!(unfilled.checks().contains(&"record-format"), "{unfilled:?}");
}

/// Adds a 3000-byte artifact from outside the repository and returns its bytes and key.
fn add_capture(repo: &Repo) -> (Vec<u8>, String) {
    let bytes: Vec<u8> = (0..=255u8).cycle().take(3000).collect();
    let source = repo.base().join("capture.bin");
    fs::write(&source, &bytes).unwrap();
    let added = repo.ok(&[
        "artifact",
        "add",
        source.to_str().unwrap(),
        "--record",
        "sleep-current",
    ]);
    let key = key_in(&added.stdout);
    let digest = key
        .strip_prefix("SHA256E-s3000--")
        .and_then(|rest| rest.strip_suffix(".bin"))
        .unwrap_or_else(|| panic!("unexpected key form: {key}"));
    assert!(
        digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "{key}"
    );
    assert_eq!(
        added.stdout,
        format!("artifact = \"{ARTIFACT}\"\nkey = \"{key}\"\n")
    );
    assert!(source.is_file(), "the original file is left in place");
    let link = repo.root.join(ARTIFACT_PATH);
    assert!(
        fs::symlink_metadata(&link).unwrap().is_symlink(),
        "artifacts are locked"
    );
    assert_eq!(
        repo.git(&["ls-files", "--stage", ARTIFACT_PATH])
            .split(' ')
            .next(),
        Some("120000")
    );
    (bytes, key)
}

/// `make test` runs from the hook of a commit, which gets these variables from git.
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

#[test]
fn a_store_is_built_checked_and_its_artifact_fetched_end_to_end() {
    let repo = Repo::new();
    init_and_draft(&repo);
    let (bytes, key) = add_capture(&repo);
    let link = repo.root.join(ARTIFACT_PATH);

    repo.write(
        "firmware/power.c",
        "void sleep(void) {\n    enter_system_off();\n}\n",
    );
    let stems = format!(
        "{}{}",
        artifact_stem(ARTIFACT, &key),
        source_stem("firmware/power.c", "enter_system_off();")
    );
    repo.write(
        "epistem/sleep-current.md",
        &record_text("sleep-current", "medium", &stems),
    );
    let stale_index = repo.epistem(&["check"]);
    assert_eq!(stale_index.code, 1, "{stale_index:?}");
    assert_eq!(stale_index.checks(), ["index-block"]);

    assert_eq!(
        repo.ok(&["index"]).stdout,
        "wrote the epistem block to AGENTS.md\n"
    );
    let agents = repo.read("AGENTS.md");
    assert!(agents.starts_with("# Agents\n\nBuild with make.\n\n<!-- epistem:begin -->\n"));
    assert!(agents.contains("\n- `epistem/sleep-current.md`: topic of sleep-current\n"));
    assert_eq!(
        repo.ok(&["index"]).stdout,
        "the epistem block in AGENTS.md is up to date\n"
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    repo.commit_all("add the store");

    let remote = repo.base().join("remote");
    fs::create_dir(&remote).unwrap();
    let directory = format!("directory={}", remote.display());
    repo.git(&[
        "annex",
        "initremote",
        "store",
        "type=directory",
        &directory,
        "encryption=none",
        "--private",
    ]);
    repo.git(&["annex", "copy", "--quiet", "--to", "store", ARTIFACT_PATH]);
    repo.git(&["annex", "drop", "--quiet", ARTIFACT_PATH]);
    assert!(
        fs::read(&link).is_err(),
        "a locked file without content fails to open"
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    let got = repo.ok(&["artifact", "get", ARTIFACT]);
    assert_eq!(got.stdout, format!("{}\n", link.display()));
    assert_eq!(fs::read(&link).unwrap(), bytes);

    assert_eq!(
        repo.ok(&["list"]).stdout,
        "sleep-current  [supported]  medium  topic of sleep-current\n"
    );
    let shown = repo.ok(&["show", "sleep-current"]);
    assert!(
        shown
            .stdout
            .starts_with("sleep-current [supported] confidence: medium\n\n+++\n")
    );
    assert!(shown.stdout.ends_with("The reason for the confidence.\n"));
}

#[test]
fn a_cited_key_has_to_match_the_artifact() {
    let repo = Repo::new();
    repo.ok(&["init"]);
    let key = repo.add_artifact("sleep-current", b"first capture");
    let other_key = key.replace("SHA256E-s13--", "SHA256E-s14--");
    assert_ne!(key, other_key);

    repo.record("sleep-current", &artifact_stem(ARTIFACT, &other_key));
    let mismatch = repo.epistem(&["check"]);
    assert_eq!(mismatch.code, 1, "{mismatch:?}");
    assert_eq!(mismatch.checks(), ["artifact-key"]);
    assert!(
        mismatch.stdout.contains(&format!("has key `{key}`")),
        "{mismatch:?}"
    );

    repo.record("sleep-current", &artifact_stem(ARTIFACT, &key));
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    repo.record(
        "sleep-current",
        &artifact_stem(".artifacts/sleep-current/missing.bin", &key),
    );
    let missing = repo.epistem(&["check"]);
    assert_eq!(missing.code, 1, "{missing:?}");
    // The artifact that is there is now cited by no stem.
    assert_eq!(missing.checks(), ["artifact-uncited", "artifact-key"]);
    assert!(
        missing.stdout.contains("is not in the store"),
        "{missing:?}"
    );
}

#[test]
fn a_file_under_artifacts_that_is_an_ordinary_blob_is_an_error() {
    let repo = Repo::new();
    repo.ok(&["init"]);
    repo.write(
        "epistem/.artifacts/sleep-current/notes.txt",
        "added with git add\n",
    );
    repo.git(&["add", "epistem/.artifacts/sleep-current/notes.txt"]);

    let run = repo.epistem(&["check"]);
    assert_eq!(run.code, 1, "{run:?}");
    assert_eq!(run.checks(), ["artifact-blob"]);
    assert!(
        run.stdout
            .starts_with("epistem/.artifacts/sleep-current/notes.txt: error: ")
    );

    // A stem that cites the blob cannot have a matching key.
    repo.record(
        "sleep-current",
        &artifact_stem(".artifacts/sleep-current/notes.txt", "SHA256E-s19--00.txt"),
    );
    assert_eq!(
        repo.epistem(&["check"]).checks(),
        ["artifact-blob", "artifact-key"]
    );
}

#[test]
fn a_symbolic_link_under_artifacts_that_is_not_annexed_is_an_error() {
    let repo = Repo::new();
    repo.ok(&["init"]);
    let key = repo.add_artifact("sleep-current", b"an annexed capture");
    repo.record("sleep-current", &artifact_stem(ARTIFACT, &key));
    let link = repo.root.join("epistem/.artifacts/sleep-current/link.bin");
    std::os::unix::fs::symlink("../../../README.md", &link).unwrap();
    repo.git(&["add", "epistem/.artifacts/sleep-current/link.bin"]);

    let run = repo.epistem(&["check"]);
    assert_eq!(run.code, 1, "{run:?}");
    assert_eq!(
        run.stdout,
        "epistem/.artifacts/sleep-current/link.bin: error: a symbolic link that git-annex does not know: add artifacts with `epistem artifact add` [artifact-blob]\n1 error, 0 warnings\n"
    );
}

#[test]
fn an_artifact_with_no_known_copy_is_a_warning() {
    let repo = Repo::new();
    repo.ok(&["init"]);
    let key = repo.add_artifact("sleep-current", b"the only copy");
    repo.record("sleep-current", &artifact_stem(ARTIFACT, &key));
    repo.commit_all("add the store");
    repo.git(&["annex", "drop", "--quiet", "--force", ARTIFACT_PATH]);

    let run = repo.ok(&["check"]);
    assert_eq!(run.checks(), ["artifact-copies"]);
    assert_eq!(run.last_line(), "0 errors, 1 warning");

    let get = repo.epistem(&["artifact", "get", ARTIFACT]);
    assert_eq!(get.code, 2, "{get:?}");
    // What follows is git-annex's own reason, in its words.
    assert!(
        get.stderr.starts_with(&format!(
            "epistem: `git annex get --json --json-error-messages -- {ARTIFACT_PATH}` failed: "
        )),
        "{get:?}"
    );
}

#[test]
fn artifact_add_refuses_what_it_cannot_store_as_an_artifact() {
    let repo = Repo::new();
    let source = repo.base().join("capture.bin");
    fs::write(&source, b"bytes").unwrap();
    let source = source.to_str().unwrap();

    let before_init = repo.epistem(&["artifact", "add", source, "--record", "sleep-current"]);
    assert_eq!(before_init.code, 2, "{before_init:?}");
    assert!(
        before_init.stderr.contains("run `epistem init`"),
        "{before_init:?}"
    );
    assert!(
        !repo.root.join("epistem").exists(),
        "nothing is copied before the store is set up"
    );

    repo.ok(&["init"]);
    repo.record("sleep-current", "");
    let no_record = repo.epistem(&["artifact", "add", source]);
    assert_eq!(no_record.code, 2, "{no_record:?}");
    assert!(
        no_record.stderr.contains("--record <id> is required"),
        "{no_record:?}"
    );

    let bad_record = repo.epistem(&["artifact", "add", source, "--record", "Not A Slug"]);
    assert_eq!(bad_record.code, 2, "{bad_record:?}");

    // Adding the same content again changes nothing and prints the same lines.
    let first = repo.ok(&["artifact", "add", source, "--record", "sleep-current"]);
    let again = repo.ok(&["artifact", "add", source, "--record", "sleep-current"]);
    assert_eq!(again.stdout, first.stdout);
    assert!(
        first
            .stdout
            .starts_with("artifact = \".artifacts/sleep-current/")
    );
    // Other content under the same name is refused.
    let original = fs::read(source).unwrap();
    fs::write(source, b"other bytes").unwrap();
    let other = repo.epistem(&["artifact", "add", source, "--record", "sleep-current"]);
    assert_eq!(other.code, 2, "{other:?}");
    assert!(
        other.stderr.contains("already exists with other content"),
        "{other:?}"
    );
    fs::write(source, original).unwrap();

    // A file placed in the store by hand is annexed where it is.
    repo.write("epistem/.artifacts/sleep-current/second.bin", "more bytes");
    let second = "epistem/.artifacts/sleep-current/second.bin";
    let other_record = repo.epistem(&["artifact", "add", second, "--record", "other-record"]);
    assert_eq!(other_record.code, 2, "{other_record:?}");
    assert!(
        other_record
            .stderr
            .contains("is stored under record `sleep-current` and stays there"),
        "{other_record:?}"
    );
    let in_place = repo.ok(&[
        "artifact",
        "add",
        "epistem/.artifacts/sleep-current/second.bin",
    ]);
    assert!(
        in_place
            .stdout
            .starts_with("artifact = \".artifacts/sleep-current/second.bin\"\n")
    );
    // Both files are artifacts now, and no stem cites either yet.
    assert_eq!(
        repo.ok(&["check"]).checks(),
        ["artifact-uncited", "artifact-uncited"]
    );
}

/// A directory holding a `git-annex` that reports `version` and fails on anything epistem
/// could call. `filter-process` goes to the real git-annex: git runs it itself, through the
/// filter that `init` configured, when it compares a file whose index entry may be stale.
fn fake_annex(repo: &Repo, version: &str) -> PathBuf {
    let real = std::env::split_paths(&std::env::var("PATH").unwrap())
        .map(|dir| dir.join("git-annex"))
        .find(|candidate| candidate.is_file())
        .unwrap();
    let bin = repo.base().join("bin");
    fs::create_dir(&bin).unwrap();
    let script = bin.join("git-annex");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\ncase \"$1\" in\n  version) echo {version}; exit 0 ;;\n  filter-process) exec {} \"$@\" ;;\nesac\necho \"unexpected call: $*\" >&2\nexit 1\n",
            real.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

#[test]
fn a_git_annex_older_than_the_minimum_matters_only_where_git_annex_is_needed() {
    let mut repo = Repo::new();
    repo.ok(&["init"]);
    repo.record("plain", "");
    repo.commit_all("a store without artifacts");
    let real_path = std::env::var("PATH").unwrap();
    let old = format!("{}:{real_path}", fake_annex(&repo, "10.20261025").display());

    // Without artifacts the check needs no git-annex, so an old one is no worse than
    // none: the store passes, in a commit hook and in an agent hook as well.
    repo.path = Some(old.clone());
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    assert_eq!(
        repo.ok(&["check", "--staged"]).stdout,
        "0 errors, 0 warnings\n"
    );
    let hook = repo.epistem(&["check", "--agent-hook"]);
    assert_eq!(
        (hook.code, hook.stdout.as_str(), hook.stderr.as_str()),
        (0, "", "")
    );
    // The commands that use git-annex say why they cannot.
    let init = repo.epistem(&["init"]);
    assert_eq!(init.code, 2, "{init:?}");
    assert!(init.stderr.contains("older than the minimum"), "{init:?}");

    // With an artifact, the check cannot do its work and says so.
    repo.path = None;
    let key = repo.add_artifact("sleep-current", b"capture bytes");
    repo.record("sleep-current", &artifact_stem(ARTIFACT, &key));
    repo.path = Some(old);
    let check = repo.epistem(&["check"]);
    assert_eq!(check.code, 1, "{check:?}");
    let report = "epistem: error: git-annex 10.20261025 is older than the minimum 10.20261026, so the artifacts cannot be checked. Upgrading it is for the person who runs this machine: tell them, and do not install packages yourself [annex-version]\n\
                  1 error, 0 warnings\n";
    assert_eq!(check.stdout, report);
    // The agent is held to report it, and is not told to fix it.
    let hook = repo.epistem(&["check", "--agent-hook"]);
    assert_eq!(
        (hook.code, hook.stdout.as_str(), hook.stderr.as_str()),
        (2, "", report)
    );
}

/// The directory of the first `git` on `PATH`.
fn git_dir() -> PathBuf {
    let path = std::env::var("PATH").unwrap();
    std::env::split_paths(&path)
        .find(|dir| dir.join("git").is_file())
        .unwrap()
}

#[test]
fn a_store_without_artifacts_is_checked_without_git_annex() {
    let mut repo = Repo::new();
    repo.ok(&["init"]);
    repo.record("sleep-current", "");

    // A PATH with git and no git-annex: a wrapper script in an otherwise empty directory.
    let bin = repo.base().join("bin");
    fs::create_dir(&bin).unwrap();
    let wrapper = bin.join("git");
    fs::write(
        &wrapper,
        format!("#!/bin/sh\nexec {}/git \"$@\"\n", git_dir().display()),
    )
    .unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    repo.path = Some(bin.display().to_string());

    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    assert_eq!(
        repo.ok(&["list"]).stdout,
        "sleep-current  [hypothesis]  medium  topic of sleep-current\n"
    );

    let stems = artifact_stem(ARTIFACT, "SHA256E-s1--00.bin");
    repo.write(
        "epistem/sleep-current.md",
        &record_text("sleep-current", "medium", &stems),
    );
    let check = repo.epistem(&["check"]);
    assert_eq!(check.code, 1, "{check:?}");
    assert_eq!(check.checks(), ["annex-version"]);
    assert!(
        check.stdout.contains("git-annex is not available"),
        "{check:?}"
    );
}

#[test]
fn changed_stems_with_the_same_confidence_are_an_error() {
    let repo = Repo::new();
    repo.store();
    repo.record("batch-limit", &command_stem("batch: 100", "2026-12-01"));
    assert_eq!(
        repo.ok(&["check"]).stdout,
        "0 errors, 0 warnings\n",
        "nothing to compare before the first commit"
    );
    repo.commit_all("add the record");

    let rewritten = command_stem("batch: 50", "2026-12-14");
    repo.write(
        "epistem/batch-limit.md",
        &record_text("batch-limit", "medium", &rewritten),
    );
    let unchanged = "epistem/batch-limit.md: error: its stems changed since HEAD while `confidence` (`medium`) and `assessed` did not: judge the confidence against the stems again, then run `epistem assess batch-limit`, with `--confidence <level>` when the value changes [confidence-unchanged]\n\
                     1 error, 0 warnings\n";
    let run = repo.epistem(&["check"]);
    assert_eq!(run.code, 1, "{run:?}");
    assert_eq!(run.stdout, unchanged);

    // A new value clears the error.
    repo.write(
        "epistem/batch-limit.md",
        &record_text("batch-limit", "high", &rewritten),
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    // So does adding `assessed` to a record that had none, with the value kept.
    let assessed_on = |day: &str, stems: &str| {
        record_text("batch-limit", "medium", stems)
            .replace("recheck = ", &format!("assessed = \"{day}\"\nrecheck = "))
    };
    repo.write(
        "epistem/batch-limit.md",
        &assessed_on("2026-11-13", &rewritten),
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    // Against a base that already has the new stems there is nothing to report.
    repo.commit_all("recheck the limit");
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    assert_eq!(
        repo.ok(&["check", "--base", "HEAD~1"]).stdout,
        "0 errors, 0 warnings\n",
        "`assessed` was added since that base"
    );

    // Stems change again with the same value and the same `assessed`: nothing says the
    // value was judged against them. A later `assessed` does.
    let again = command_stem("batch: 25", "2026-12-14");
    repo.write("epistem/batch-limit.md", &assessed_on("2026-11-13", &again));
    assert_eq!(repo.epistem(&["check"]).stdout, unchanged);
    repo.write("epistem/batch-limit.md", &assessed_on("2026-11-14", &again));
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    let unknown = repo.epistem(&["check", "--base", "no-such-branch"]);
    assert_eq!(unknown.code, 2, "{unknown:?}");
    assert!(
        unknown.stderr.contains("does not name a commit"),
        "{unknown:?}"
    );
}

#[test]
fn a_quote_that_left_its_file_fails_the_check_and_marks_the_record() {
    let repo = Repo::new();
    repo.store();
    repo.write("src/limits.py", "MAX_BATCH = 100\n");
    repo.record(
        "batch-limit",
        &source_stem("src/limits.py", "MAX_BATCH = 100"),
    );
    repo.record(
        "refund-plan",
        "\n[[stem]]\nprovenance = \"record\"\nid = \"batch-limit\"\n",
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    repo.write("src/limits.py", "MAX_BATCH = 50\n");
    let run = repo.epistem(&["check"]);
    assert_eq!(run.code, 1, "{run:?}");
    assert_eq!(
        run.stdout,
        "epistem/batch-limit.md: error: stem 1 (source): the quote is not in `src/limits.py`: quote the file again with `epistem stem refresh batch-limit 1 lines=<n>-<m>` [source-drift]\n1 error, 0 warnings\n"
    );
    assert_eq!(
        repo.ok(&["list"]).stdout,
        "batch-limit  [needs-recheck]  medium  topic of batch-limit\n\
         refund-plan  [needs-recheck]  medium  topic of refund-plan\n"
    );
    let shown = repo.ok(&["show", "refund-plan"]);
    let expected_head = "refund-plan [needs-recheck] confidence: medium\n\
                         - stem 1 (record): record `batch-limit` needs a recheck\n\
                         Recheck before relying on it: Run the recheck.\n";
    assert!(shown.stdout.starts_with(expected_head), "{shown:?}");
}

#[test]
fn a_stem_past_its_expiry_date_is_a_warning() {
    let mut repo = Repo::new();
    repo.store();
    repo.record("batch-limit", &command_stem("batch: 50", "2026-12-01"));
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    repo.today = "2026-12-02".to_owned();
    let run = repo.ok(&["check"]);
    assert_eq!(
        run.stdout,
        "epistem/batch-limit.md: warning: stem 1 (command): expired on 2026-12-01: run the command again and pipe its output to `epistem stem refresh batch-limit 1` [stem-expired]\n0 errors, 1 warning\n"
    );
    assert!(
        repo.ok(&["list"])
            .stdout
            .starts_with("batch-limit  [needs-recheck]")
    );
}

#[test]
fn record_errors_of_every_kind_are_reported_in_one_run() {
    let repo = Repo::new();
    repo.store();
    let token = format!("ghp_{}", "a".repeat(36));
    repo.record(
        "leaky",
        &command_stem(&format!("token {token}"), "2026-12-01"),
    );
    repo.record(
        "dangling",
        "\n[[stem]]\nprovenance = \"record\"\nid = \"deleted\"\n",
    );
    repo.record("unsourced", "\n[[stem]]\nprovenance = \"post\"\nurl = \"https://example.com/thread/1\"\nquote = \"q\"\nobserved = \"2026-11-01\"\n");
    let long_body = "x".repeat(5000);
    repo.write(
        "epistem/oversized.md",
        &record_text("oversized", "low", "").replace("The claim of oversized.", &long_body),
    );
    repo.ok(&["index"]);
    repo.write("epistem/unreadable.md", "# Notes\n\nNot a record.\n");

    let run = repo.epistem(&["check"]);
    assert_eq!(run.code, 1, "{run:?}");
    assert_eq!(
        run.checks(),
        [
            "premise-missing",
            "secret",
            "budget",
            "record-format",
            "stem-field"
        ],
        "{run:?}"
    );
    assert!(!run.stdout.contains(&token), "the secret is not echoed");
    assert_eq!(run.last_line(), "5 errors, 0 warnings");
}

#[test]
fn commands_work_from_a_subdirectory_a_worktree_and_with_root() {
    let repo = Repo::new();
    repo.ok(&["init"]);
    let key = repo.add_artifact("sleep-current", b"capture bytes");
    repo.record("sleep-current", &artifact_stem(ARTIFACT, &key));
    repo.write("src/lib/mod.rs", "// code\n");
    repo.commit_all("add the store");
    let listing = "sleep-current  [supported]  medium  topic of sleep-current\n";

    let subdirectory = repo.root.join("src/lib");
    assert_eq!(repo.epistem_in(&subdirectory, &["list"]).stdout, listing);
    let cited = repo.epistem_in(&subdirectory, &["artifact", "get", ARTIFACT]);
    assert_eq!(cited.code, 0, "{cited:?}");

    let elsewhere = repo.base();
    let outside = repo.epistem_in(&elsewhere, &["list"]);
    assert_eq!(outside.code, 2, "{outside:?}");
    assert!(
        outside.stderr.contains("is not inside a git work tree"),
        "{outside:?}"
    );
    let rooted = repo.epistem_in(&elsewhere, &["--root", repo.root.to_str().unwrap(), "list"]);
    assert_eq!(rooted.stdout, listing);

    // git-annex replaces a linked worktree's `.git` file with a symbolic link.
    let worktree = repo.base().join("worktree");
    repo.git(&[
        "worktree",
        "add",
        "--quiet",
        worktree.to_str().unwrap(),
        "-b",
        "side",
    ]);
    let check = repo.epistem_in(&worktree, &["check"]);
    assert_eq!(
        (check.code, check.stdout.as_str()),
        (0, "0 errors, 0 warnings\n"),
        "{check:?}"
    );
    let got = repo.epistem_in(&worktree, &["artifact", "get", ARTIFACT]);
    assert_eq!(got.code, 0, "{got:?}");
    assert_eq!(
        fs::read(worktree.join(ARTIFACT_PATH)).unwrap(),
        b"capture bytes"
    );
}

#[test]
fn new_refuses_a_bad_id_and_an_existing_record() {
    let repo = Repo::new();
    repo.store();
    let bad = repo.epistem(&["new", "Sleep_Current", "--topic", "t", "--draft"]);
    assert_eq!(bad.code, 2, "{bad:?}");
    assert!(bad.stderr.contains("is not a valid record id"), "{bad:?}");

    repo.ok(&[
        "new",
        "sleep-current",
        "--topic",
        "t",
        "--confidence",
        "low",
        "--recheck",
        "Measure it.",
        "--draft",
    ]);
    let before = repo.read("epistem/sleep-current.md");
    assert!(
        before.contains("confidence = \"low\"\nrecheck = \"Measure it.\"\n"),
        "{before}"
    );
    let again = repo.epistem(&["new", "sleep-current", "--topic", "another", "--draft"]);
    assert_eq!(again.code, 2, "{again:?}");
    assert!(
        again
            .stderr
            .contains("epistem/sleep-current.md already exists"),
        "{again:?}"
    );
    assert_eq!(
        repo.read("epistem/sleep-current.md"),
        before,
        "the record is not overwritten"
    );

    let missing = repo.epistem(&["show", "no-such-record"]);
    assert_eq!(missing.code, 2, "{missing:?}");
}

#[test]
fn artifact_add_is_not_changed_by_the_settings_of_the_clone() {
    let repo = Repo::new();
    repo.ok(&["init"]);
    // Each of these makes a plain `git annex add` store a small file some other way: as
    // a git blob, as an unlocked pointer file, or under a key that is not SHA256E.
    repo.git(&["config", "annex.largefiles", "largerthan=1MB"]);
    repo.git(&["config", "annex.addunlocked", "true"]);
    repo.git(&["config", "annex.backend", "MD5E"]);

    let key = repo.add_artifact("sleep-current", b"a small capture");
    assert!(key.starts_with("SHA256E-s15--"), "{key}");
    let link = repo.root.join(ARTIFACT_PATH);
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    repo.record("sleep-current", &artifact_stem(ARTIFACT, &key));
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
}

#[test]
fn artifacts_need_annex_dotfiles() {
    let repo = Repo::new();
    repo.git(&["annex", "init", "--quiet", "test clone"]);
    let source = repo.base().join("capture.bin");
    fs::write(&source, b"bytes").unwrap();
    let source = source.to_str().unwrap();

    // Without the setting, git-annex adds a file under a dot directory to git as a blob.
    let unset = repo.epistem(&["artifact", "add", source, "--record", "sleep-current"]);
    assert_eq!(unset.code, 2, "{unset:?}");
    assert!(
        unset.stderr.contains("annex.dotfiles is not set"),
        "{unset:?}"
    );
    assert!(!repo.root.join("epistem").exists());

    // A value in the clone's own configuration overrides the one `init` sets for every
    // clone, so `init` cannot make the store usable here.
    repo.git(&["config", "annex.dotfiles", "false"]);
    let overridden = repo.epistem(&["init"]);
    assert_eq!(overridden.code, 2, "{overridden:?}");
    assert!(
        overridden.stderr.contains("annex.dotfiles is false"),
        "{overridden:?}"
    );
    let still_unset = repo.epistem(&["artifact", "add", source, "--record", "sleep-current"]);
    assert_eq!(still_unset.code, 2, "{still_unset:?}");
    assert_eq!(
        still_unset.stderr,
        "epistem: annex.dotfiles is not set to true, so git-annex would add the file to git as an ordinary blob: run `epistem init`\n"
    );
    assert!(!repo.root.join("epistem/.artifacts").exists());

    repo.git(&["config", "--unset", "annex.dotfiles"]);
    repo.ok(&["init"]);
    repo.record("sleep-current", "");
    repo.ok(&["artifact", "add", source, "--record", "sleep-current"]);
    assert_eq!(
        repo.git(&["ls-files", "--stage", ARTIFACT_PATH])
            .split(' ')
            .next(),
        Some("120000")
    );
}

#[test]
fn a_clone_inherits_the_store_settings_and_fetches_from_its_origin() {
    let repo = Repo::new();
    repo.ok(&["init"]);
    let key = repo.add_artifact("sleep-current", b"capture bytes");
    repo.record("sleep-current", &artifact_stem(ARTIFACT, &key));
    repo.commit_all("add the store");

    let clone = repo.base().join("clone");
    repo.git(&["clone", "--quiet", ".", clone.to_str().unwrap()]);
    let link = clone.join(ARTIFACT_PATH);
    assert!(
        fs::read(&link).is_err(),
        "a clone starts without the content"
    );

    let check = repo.epistem_in(&clone, &["check"]);
    assert_eq!(
        (check.code, check.stdout.as_str()),
        (0, "0 errors, 0 warnings\n"),
        "{check:?}"
    );
    let got = repo.epistem_in(&clone, &["artifact", "get", ARTIFACT]);
    assert_eq!(got.code, 0, "{got:?}");
    assert_eq!(fs::read(&link).unwrap(), b"capture bytes");

    // `annex.dotfiles` was set for every clone, so a new artifact is annexed here too.
    let second = repo.base().join("second.bin");
    fs::write(&second, b"second capture").unwrap();
    let added = repo.epistem_in(
        &clone,
        &[
            "artifact",
            "add",
            second.to_str().unwrap(),
            "--record",
            "sleep-current",
        ],
    );
    assert_eq!(added.code, 0, "{added:?}");
    let added_link = clone.join("epistem/.artifacts/sleep-current/second.bin");
    assert!(fs::symlink_metadata(added_link).unwrap().is_symlink());
}

#[test]
fn a_record_inferred_only_from_a_guess_is_a_hypothesis() {
    let repo = Repo::new();
    repo.store();
    repo.record("guess", "");
    repo.record(
        "conclusion",
        "\n[[stem]]\nprovenance = \"record\"\nid = \"guess\"\n",
    );

    assert_eq!(
        repo.ok(&["list"]).stdout,
        "conclusion  [hypothesis]  medium  topic of conclusion\n\
         guess  [hypothesis]  medium  topic of guess\n"
    );
    let shown = repo.ok(&["show", "conclusion"]);
    let expected_head = "conclusion [hypothesis] confidence: medium\n\
                         - stem 1 (record): record `guess` is a hypothesis\n\
                         Check before relying on it: Run the recheck.\n";
    assert!(shown.stdout.starts_with(expected_head), "{shown:?}");
    // A hypothesis is a valid record, so the check has nothing to report.
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
}

#[test]
fn marker_lines_shown_in_a_code_fence_are_left_alone() {
    let repo = Repo::new();
    let documented = "# Agents\n\nThe store's block looks like this:\n\n```markdown\n<!-- epistem:begin -->\n<!-- epistem:end -->\n```\n";
    repo.write("AGENTS.md", documented);
    // Without the directory there would be no store to check.
    fs::create_dir(repo.root.join("epistem")).unwrap();

    let check = repo.epistem(&["check"]);
    assert_eq!(check.code, 1, "{check:?}");
    assert_eq!(
        check.stdout,
        "AGENTS.md: error: there is no epistem block: run `epistem index` [index-block]\n1 error, 0 warnings\n"
    );

    repo.ok(&["index"]);
    let agents = repo.read("AGENTS.md");
    let appended = agents
        .strip_prefix(documented)
        .unwrap_or_else(|| panic!("the existing text changed: {agents}"));
    assert!(
        appended.starts_with("\n<!-- epistem:begin -->\n## Project knowledge\n"),
        "{agents}"
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
}

#[test]
fn a_source_stem_that_cites_its_own_record_is_an_error() {
    let repo = Repo::new();
    repo.store();
    repo.record(
        "self-proof",
        &source_stem("epistem/self-proof.md", "The claim of self-proof."),
    );

    let check = repo.epistem(&["check"]);
    assert_eq!(check.code, 1, "{check:?}");
    assert_eq!(check.checks(), ["stem-field"]);
    assert!(
        check
            .stdout
            .contains("`path` is inside `epistem/`: cite a record with a `record` stem"),
        "{check:?}"
    );
    assert_eq!(
        repo.ok(&["list"]).stdout,
        "self-proof  [invalid]  medium  topic of self-proof\n"
    );
}

#[test]
fn a_markdown_file_in_a_subdirectory_of_the_store_is_an_error() {
    let repo = Repo::new();
    repo.ok(&["init"]);
    repo.record("in-place", "");
    repo.write(
        "epistem/sub/hidden.md",
        &record_text("hidden", "medium", ""),
    );
    repo.write(
        "epistem/.artifacts/in-place/readme.md",
        "notes about a capture\n",
    );

    let check = repo.epistem(&["check"]);
    assert_eq!(check.code, 1, "{check:?}");
    assert_eq!(
        check.stdout,
        "epistem/sub/hidden.md: error: records must be directly in `epistem/`: move the file there or delete it [record-location]\n1 error, 0 warnings\n"
    );
}

#[test]
fn a_placeholder_password_in_a_quoted_url_passes_the_check() {
    let repo = Repo::new();
    repo.store();
    let stem = |url: &str| {
        format!(
            "\n[[stem]]\nprovenance = \"document\"\ntitle = \"Deployment guide\"\nrevision = \"3\"\nlocator = \"Database\"\nquote = \"DATABASE_URL={url}\"\nobserved = \"2026-11-14\"\n"
        )
    };
    repo.record(
        "database-url",
        &stem("postgres://USER:PASSWORD@HOST:5432/db"),
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    repo.record(
        "database-url",
        &stem("postgres://app:hunter2@db.example:5432/db"),
    );
    let check = repo.epistem(&["check"]);
    assert_eq!(check.code, 1, "{check:?}");
    assert_eq!(check.checks(), ["secret"]);
}

#[test]
fn impossible_stem_dates_are_errors() {
    let repo = Repo::new();
    repo.store();
    let stem = "\n[[stem]]\nprovenance = \"command\"\nrun = \"paylane limits\"\noutput = \"batch: 50\"\nobserved = \"2027-01-01\"\nexpires = \"2026-12-01\"\n";
    repo.record("batch-limit", stem);

    let check = repo.epistem(&["check"]);
    assert_eq!(check.code, 1, "{check:?}");
    assert_eq!(
        check.stdout,
        "epistem/batch-limit.md: error: stem 1 (command): `expires` (2026-12-01) is before `observed` (2027-01-01) [stem-field]\n\
         epistem/batch-limit.md: error: stem 1 (command): `observed` is 2027-01-01, more than a day after today (2026-11-14) [stem-field]\n\
         2 errors, 0 warnings\n"
    );
}

/// The clone's `annex.uuid`, which git-annex sets when it initializes the clone.
fn annex_uuid(repo: &Repo, clone: &Path) -> Option<String> {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(clone)
        .args(["config", "--get", "annex.uuid"]);
    repo.isolate(&mut command);
    let output = command.output().unwrap();
    output
        .status
        .success()
        .then(|| String::from_utf8(output.stdout).unwrap())
}

#[test]
fn only_check_and_artifact_get_initialize_git_annex_in_a_clone() {
    let repo = Repo::new();
    repo.ok(&["init"]);
    repo.record("plain", "");
    repo.commit_all("a store without artifacts");
    let plain_clone = repo.base().join("plain-clone");
    repo.git(&["clone", "--quiet", ".", plain_clone.to_str().unwrap()]);
    assert_eq!(repo.epistem_in(&plain_clone, &["check"]).code, 0);
    assert_eq!(
        annex_uuid(&repo, &plain_clone),
        None,
        "nothing to ask git-annex about"
    );

    let key = repo.add_artifact("sleep-current", b"capture bytes");
    repo.record("sleep-current", &artifact_stem(ARTIFACT, &key));
    repo.commit_all("add an artifact");
    let clone = repo.base().join("clone");
    repo.git(&["clone", "--quiet", ".", clone.to_str().unwrap()]);
    for args in [&["list"][..], &["show", "plain"], &["index"]] {
        assert_eq!(repo.epistem_in(&clone, args).code, 0, "{args:?}");
    }
    assert_eq!(
        annex_uuid(&repo, &clone),
        None,
        "reading records does not need git-annex"
    );
    assert_eq!(repo.epistem_in(&clone, &["check"]).code, 0);
    assert!(
        annex_uuid(&repo, &clone).is_some(),
        "check asked git-annex about the artifact"
    );

    let second_clone = repo.base().join("second-clone");
    repo.git(&["clone", "--quiet", ".", second_clone.to_str().unwrap()]);
    assert_eq!(
        repo.epistem_in(&second_clone, &["artifact", "get", ARTIFACT])
            .code,
        0
    );
    assert!(annex_uuid(&repo, &second_clone).is_some());
}

#[test]
fn records_come_in_id_order_in_list_index_and_check() {
    let repo = Repo::new();
    repo.ok(&["init"]);
    // Sorted by file name, `annex.md` would come after `annex-linux.md`: `.` is after
    // `-` in ASCII.
    let expired = command_stem("limit 50", "2026-11-01");
    repo.record("annex-linux", &expired);
    repo.record("annex", &expired);

    let list = repo.ok(&["list"]);
    let listed: Vec<&str> = list
        .stdout
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert_eq!(listed, ["annex", "annex-linux"]);

    let agents = repo.read("AGENTS.md");
    let indexed: Vec<&str> = agents
        .lines()
        .filter(|line| line.starts_with("- `epistem/"))
        .collect();
    assert_eq!(
        indexed,
        [
            "- `epistem/annex.md`: topic of annex",
            "- `epistem/annex-linux.md`: topic of annex-linux"
        ]
    );

    assert_eq!(
        repo.ok(&["check"]).stdout,
        "epistem/annex.md: warning: stem 1 (command): expired on 2026-11-01: run the command again and pipe its output to `epistem stem refresh annex 1` [stem-expired]\n\
         epistem/annex-linux.md: warning: stem 1 (command): expired on 2026-11-01: run the command again and pipe its output to `epistem stem refresh annex-linux 1` [stem-expired]\n\
         0 errors, 2 warnings\n"
    );
}

#[test]
fn the_topic_limit_does_not_depend_on_the_length_of_the_id() {
    let repo = Repo::new();
    repo.store();
    let id = "a-record-whose-id-is-forty-characters-xx";
    let with_topic = |topic: &str| {
        repo.write(
            &format!("epistem/{id}.md"),
            &record_text(id, "low", "").replace(&format!("topic of {id}"), topic),
        );
        repo.ok(&["index"]);
        repo.epistem(&["check"])
    };

    let fits = with_topic(&"t".repeat(80));
    assert_eq!(fits.stdout, "0 errors, 0 warnings\n", "{fits:?}");

    let over = with_topic(&"t".repeat(81));
    assert_eq!(over.code, 1, "{over:?}");
    assert_eq!(
        over.stdout,
        format!(
            "epistem/{id}.md: error: `topic` is 81 characters, over the limit of 80: shorten it [budget]\n\
             1 error, 0 warnings\n"
        )
    );
}

/// The script that three of this repository's own records cite as their `run` command.
const MEASURE_SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/measure-annex-init.sh");

#[test]
fn the_measurement_script_runs_against_the_built_binary() {
    // One line per section that depends on what epistem does. The script stops with a
    // failure when a command it sets a store up with fails, so a change to the command
    // line that it has not followed fails here.
    let sections = [
        ("triggers", "after epistem check: annex.uuid set"),
        (
            "switches",
            ".noannex: epistem check exit 2; annex.uuid unset",
        ),
        ("publication", "after git push origin --all: 2"),
    ];
    // Started together, since each takes a few seconds.
    let runs = sections.map(|(section, expected)| {
        let child = Command::new(MEASURE_SCRIPT)
            .args([section, env!("CARGO_BIN_EXE_epistem")])
            // As from the hook of a commit. The script has to drop these, or its
            // repositories would use an index that is not theirs.
            .env("GIT_INDEX_FILE", "/nonexistent/index")
            .env("GIT_PREFIX", "nowhere/")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        (section, expected, child)
    });
    for (section, expected, child) in runs {
        let output = child.wait_with_output().unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(
            output.status.success(),
            "{section}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            stdout.lines().any(|line| line == expected),
            "{section}: {stdout}"
        );
    }
}

/// A record with a broken `confidence`, as the format check reports it.
const BAD_CONFIDENCE: &str = "epistem/batch-limit.md: error: `confidence` is `certain`, expected one of low, medium, high [record-format]\n\
                              1 error, 0 warnings\n";

/// The line that ends an agent-hook report when it sends the agent back to work.
const RECHECK_LINE: &str = "Fix these, then run `epistem check` again and fix what it reports before you finish: correcting a stem can raise a new finding.\n";

/// A store with one committed record, and that record's text.
fn committed_store() -> (Repo, String) {
    let repo = Repo::new();
    repo.store();
    repo.record("batch-limit", &command_stem("batch: 100", "2026-12-01"));
    repo.commit_all("add the record");
    let text = repo.read("epistem/batch-limit.md");
    (repo, text)
}

fn broken(text: &str) -> String {
    text.replace("confidence = \"medium\"", "confidence = \"certain\"")
}

#[test]
fn the_staged_check_reads_what_the_commit_records() {
    let (repo, valid) = committed_store();
    // The broken record is staged and the work tree has it fixed. The commit would
    // record the broken one.
    repo.write("epistem/batch-limit.md", &broken(&valid));
    repo.git(&["add", "epistem/batch-limit.md"]);
    repo.write("epistem/batch-limit.md", &valid);

    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    let staged = repo.epistem(&["check", "--staged"]);
    assert_eq!(staged.code, 1, "{staged:?}");
    assert_eq!(staged.stdout, BAD_CONFIDENCE);

    // The other way around: the fix is staged and the work tree is broken again.
    repo.git(&["add", "epistem/batch-limit.md"]);
    repo.write("epistem/batch-limit.md", &broken(&valid));
    assert_eq!(repo.epistem(&["check"]).code, 1);
    assert_eq!(
        repo.ok(&["check", "--staged"]).stdout,
        "0 errors, 0 warnings\n"
    );
}

#[test]
fn an_untracked_draft_does_not_fail_the_staged_check() {
    let (repo, _) = committed_store();
    repo.ok(&[
        "new",
        "draft",
        "--topic",
        "something half written",
        "--draft",
    ]);

    let work_tree = repo.epistem(&["check"]);
    assert_eq!(work_tree.code, 1, "{work_tree:?}");
    assert!(
        work_tree.checks().contains(&"record-format"),
        "{work_tree:?}"
    );
    // `new` listed the draft in the block, which is an unstaged edit of `AGENTS.md`.
    assert!(
        repo.read("AGENTS.md")
            .contains("- `epistem/draft.md`: something half written\n")
    );
    assert_eq!(
        repo.ok(&["check", "--staged"]).stdout,
        "0 errors, 0 warnings\n"
    );

    // Once staged, the draft is part of the commit and is checked.
    repo.git(&["add", "epistem/draft.md"]);
    assert_eq!(repo.epistem(&["check", "--staged"]).code, 1);
}

#[test]
fn the_staged_check_reports_a_misplaced_file_only_once_it_is_staged() {
    let (repo, _) = committed_store();
    repo.write("epistem/notes/idea.md", "# An idea\n");
    let location = "epistem/notes/idea.md: error: records must be directly in `epistem/`: move the file there or delete it [record-location]\n\
                    1 error, 0 warnings\n";

    assert_eq!(repo.epistem(&["check"]).stdout, location);
    assert_eq!(
        repo.ok(&["check", "--staged"]).stdout,
        "0 errors, 0 warnings\n"
    );
    repo.git(&["add", "epistem/notes/idea.md"]);
    // Staged, and then deleted from the work tree without staging that.
    fs::remove_dir_all(repo.root.join("epistem/notes")).unwrap();
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    assert_eq!(repo.epistem(&["check", "--staged"]).stdout, location);
}

#[test]
fn the_staged_check_reads_cited_files_and_the_block_from_the_index() {
    let repo = Repo::new();
    repo.store();
    repo.write("src/limits.py", "MAX_BATCH = 50\n");
    repo.record(
        "batch-limit",
        &source_stem("src/limits.py", "MAX_BATCH = 50"),
    );
    repo.commit_all("add the record");

    // The cited line changes in the index and not in the work tree. The stem matches the
    // file as it is there, so the file is what has to be staged.
    repo.write("src/limits.py", "MAX_BATCH = 80\n");
    repo.git(&["add", "src/limits.py"]);
    repo.write("src/limits.py", "MAX_BATCH = 50\n");
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    let staged = repo.epistem(&["check", "--staged"]);
    assert_eq!(staged.code, 1, "{staged:?}");
    assert_eq!(
        staged.stdout,
        "epistem/batch-limit.md: error: stem 1 (source): `src/limits.py` matches the stem in the work tree and not in the index: run `git add src/limits.py` [source-drift]\n\
         1 error, 0 warnings\n"
    );
    // The line differs from the stem in both, so the stem is what has to change.
    repo.write("src/limits.py", "MAX_BATCH = 90\n");
    let staged = repo.epistem(&["check", "--staged"]);
    assert_eq!(
        staged.stdout,
        "epistem/batch-limit.md: error: stem 1 (source): the quote is not in `src/limits.py`: quote the file again with `epistem stem refresh batch-limit 1 lines=<n>-<m>` [source-drift]\n\
         1 error, 0 warnings\n"
    );
    repo.write("src/limits.py", "MAX_BATCH = 50\n");
    repo.git(&["add", "src/limits.py"]);

    // A cited file that is staged for deletion is gone from the commit.
    repo.git(&["rm", "--quiet", "--cached", "src/limits.py"]);
    let staged = repo.epistem(&["check", "--staged"]);
    assert_eq!(
        staged.stdout,
        "epistem/batch-limit.md: error: stem 1 (source): `src/limits.py` is in the work tree and not in the index: run `git add src/limits.py` [source-drift]\n\
         1 error, 0 warnings\n"
    );
    repo.git(&["add", "src/limits.py"]);

    // A stale block is staged and the work tree has it regenerated, so the block only
    // has to be staged.
    let current = repo.read("AGENTS.md");
    let stale = current.replace("topic of batch-limit", "an old topic");
    repo.write("AGENTS.md", &stale);
    repo.git(&["add", "AGENTS.md"]);
    repo.write("AGENTS.md", &current);
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    assert_eq!(
        repo.epistem(&["check", "--staged"]).stdout,
        "AGENTS.md: error: the staged block does not match the staged records, and the block in the work tree does: run `git add AGENTS.md` [index-block]\n\
         1 error, 0 warnings\n"
    );
    // Stale in the work tree as well, it has to be generated first.
    repo.write("AGENTS.md", &stale);
    assert_eq!(
        repo.epistem(&["check", "--staged"]).stdout,
        "AGENTS.md: error: the epistem block is out of date: run `epistem index` [index-block]\n\
         1 error, 0 warnings\n"
    );
}

#[test]
fn the_staged_check_compares_the_index_with_the_base() {
    let (repo, valid) = committed_store();
    // New stems are staged, with the confidence and its date as they were.
    repo.write(
        "epistem/batch-limit.md",
        &valid.replace("batch: 100", "batch: 50"),
    );
    repo.git(&["add", "epistem/batch-limit.md"]);
    repo.write("epistem/batch-limit.md", &valid);

    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    let staged = repo.epistem(&["check", "--staged"]);
    assert_eq!(staged.code, 1, "{staged:?}");
    assert_eq!(staged.checks(), ["confidence-unchanged"]);
}

#[test]
fn the_staged_check_reads_an_annexed_file_that_a_stem_cites() {
    let repo = Repo::new();
    repo.ok(&["init"]);
    // A locked annexed file is a symbolic link with a relative target.
    repo.write("data/model.bin", "model bytes");
    repo.git(&["annex", "add", "--quiet", "data/model.bin"]);
    let digest = "9cb7487000bc86ac36ce83c4acfabe8878552be99572a6770f65ab1d048a5c48";
    repo.record(
        "model",
        &format!("\n[[stem]]\nprovenance = \"source\"\npath = \"data/model.bin\"\nsha256 = \"{digest}\"\n"),
    );
    repo.commit_all("add the record");
    assert!(
        fs::symlink_metadata(repo.root.join("data/model.bin"))
            .unwrap()
            .is_symlink()
    );

    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    assert_eq!(
        repo.ok(&["check", "--staged"]).stdout,
        "0 errors, 0 warnings\n"
    );
}

#[test]
fn an_annexed_file_without_its_content_is_a_warning() {
    let repo = Repo::new();
    repo.ok(&["init"]);
    repo.write("data/model.bin", "model bytes");
    repo.write("data/notes.txt", "a fact about the model\n");
    repo.git(&[
        "annex",
        "add",
        "--quiet",
        "data/model.bin",
        "data/notes.txt",
    ]);
    let digest = "9cb7487000bc86ac36ce83c4acfabe8878552be99572a6770f65ab1d048a5c48";
    repo.record(
        "model",
        &format!(
            "\n[[stem]]\nprovenance = \"source\"\npath = \"data/model.bin\"\nsha256 = \"{digest}\"\n\
             \n[[stem]]\nprovenance = \"source\"\npath = \"data/notes.txt\"\nquote = \"a fact about the model\"\n"
        ),
    );
    repo.commit_all("add the record");
    // An unlocked annexed file is a text file that names the content, where the clone
    // lacks it. A locked one is a symbolic link that leads nowhere.
    repo.git(&["annex", "unlock", "--quiet", "data/notes.txt"]);
    repo.commit_all("unlock the notes");
    repo.git(&["annex", "drop", "--quiet", "--force", "data"]);

    let missing = "epistem/model.md: warning: stem 1 (source): `data/model.bin` is an annexed file whose content is not in this clone, so the stem cannot be compared with it: get it with `git annex get data/model.bin` [content-missing]\n\
                   epistem/model.md: warning: stem 2 (source): `data/notes.txt` is an annexed file whose content is not in this clone, so the stem cannot be compared with it: get it with `git annex get data/notes.txt` [content-missing]\n\
                   0 errors, 2 warnings\n";
    assert_eq!(repo.ok(&["check"]).stdout, missing);
    assert_eq!(repo.ok(&["check", "--staged"]).stdout, missing);

    let refresh = repo.epistem(&["stem", "refresh", "model", "1"]);
    assert_eq!(refresh.code, 2, "{refresh:?}");
    assert_eq!(
        refresh.stderr,
        "epistem: stem 1 (source): `data/model.bin` is an annexed file whose content is not in this clone, so the stem cannot be compared with it: get it with `git annex get data/model.bin`\n"
    );
    let quote = repo.epistem(&["stem", "refresh", "model", "2", "lines=1"]);
    assert_eq!(quote.code, 2, "{quote:?}");
    assert!(
        quote
            .stderr
            .contains("get it with `git annex get data/notes.txt`"),
        "{quote:?}"
    );
}

#[test]
fn a_digest_is_the_same_where_a_checkout_has_windows_line_endings() {
    // The SHA-256 of each file as written here, with Unix line endings.
    let table = "492d5ea496056f1a6a6592241032fab764c321596317930b4fa0e1e8bc3b7470";
    let other = "f2c863cb01af6905bf817e5fb5989ab7239fe88cd81c4e11246acd573197e900";
    let repo = store_with_r();
    repo.write("data/table.csv", "a,b\n1,2\n");
    repo.git(&["add", "data"]);
    repo.ok(&[
        "stem",
        "add",
        "r",
        "source",
        "path=data/table.csv",
        "sha256=auto",
    ]);
    assert!(repo.read("epistem/r.md").contains(table));
    repo.commit_all("data");

    // The file as a checkout with this setting writes it.
    repo.git(&["config", "core.autocrlf", "true"]);
    repo.write("data/table.csv", "a,b\r\n1,2\r\n");
    for mode in [&["check"][..], &["check", "--staged"]] {
        assert_eq!(repo.ok(mode).stdout, "0 errors, 0 warnings\n", "{mode:?}");
    }
    assert_eq!(
        repo.ok(&["stem", "refresh", "r", "1"]).stdout,
        "stem 1 (source): `data/table.csv` still matches\n"
    );
    // A digest taken in such a checkout is the one that every checkout finds, for a
    // file that git has not seen yet as well.
    repo.write("data/other.csv", "x,y\r\n3,4\r\n");
    repo.ok(&[
        "stem",
        "add",
        "r",
        "source",
        "path=data/other.csv",
        "sha256=auto",
    ]);
    assert!(repo.read("epistem/r.md").contains(other));

    // Other content is still a difference.
    repo.write("data/table.csv", "a,b\r\n1,3\r\n");
    let changed = repo.epistem(&["check"]);
    assert_eq!(changed.code, 1, "{changed:?}");
    assert!(
        changed.stdout.starts_with(
            "epistem/r.md: error: stem 1 (source): the SHA-256 of `data/table.csv` is now "
        ),
        "{changed:?}"
    );

    // Where git stores the file as it is, its line endings are content.
    repo.git(&["config", "--unset", "core.autocrlf"]);
    repo.write("data/table.csv", "a,b\r\n1,2\r\n");
    let kept = repo.epistem(&["check"]);
    assert_eq!(kept.code, 1, "{kept:?}");
    assert_eq!(kept.checks()[0], "source-drift", "{kept:?}");
}

#[test]
fn a_repository_without_a_store_passes_the_check() {
    let repo = Repo::new();
    let message = "no epistem store here: there is no `epistem/` directory\n";
    assert_eq!(repo.ok(&["check"]).stdout, message);
    assert_eq!(repo.ok(&["check", "--staged"]).stdout, message);
    assert_eq!(
        repo.ok(&["check", "--format", "json"]).stdout,
        "{\"findings\":[],\"errors\":0,\"warnings\":0,\"exempt\":[]}\n"
    );
    assert_eq!(repo.ok(&["list"]).stdout, "");

    // A block that lists records is checked even with the directory gone.
    let (repo, _) = committed_store();
    fs::remove_dir_all(repo.root.join("epistem")).unwrap();
    let run = repo.epistem(&["check"]);
    assert_eq!(run.code, 1, "{run:?}");
    assert_eq!(run.checks(), ["index-block"]);
}

#[test]
fn findings_are_printed_as_json_and_a_strict_run_fails_on_a_warning() {
    let repo = Repo::new();
    repo.store();
    repo.record("batch-limit", &command_stem("batch: 100", "2026-11-01"));

    let json = repo.ok(&["check", "--format", "json"]);
    assert_eq!(
        json.stdout,
        "{\"findings\":[{\"severity\":\"warning\",\"check\":\"stem-expired\",\"location\":\"epistem/batch-limit.md\",\"message\":\"stem 1 (command): expired on 2026-11-01: run the command again and pipe its output to `epistem stem refresh batch-limit 1`\"}],\"errors\":0,\"warnings\":1,\"exempt\":[]}\n"
    );

    let strict = repo.epistem(&["check", "--strict"]);
    assert_eq!(strict.code, 1, "{strict:?}");
    assert_eq!(
        strict.stdout,
        "epistem/batch-limit.md: warning: stem 1 (command): expired on 2026-11-01: run the command again and pipe its output to `epistem stem refresh batch-limit 1` [stem-expired]\n\
         0 errors, 1 warning\n"
    );
}

#[test]
fn the_agent_hook_run_reports_on_standard_error_with_exit_code_2() {
    let (repo, valid) = committed_store();
    let hook = ["check", "--agent-hook"];

    // A store that passes prints nothing, whatever the harness sent.
    for input in [
        "",
        "{\"hook_event_name\":\"Stop\",\"stop_hook_active\":false}",
    ] {
        let run = repo.epistem_fed(&repo.root, &hook, input);
        assert_eq!(
            (run.code, run.stdout.as_str(), run.stderr.as_str()),
            (0, "", "")
        );
    }

    repo.write("epistem/batch-limit.md", &broken(&valid));
    let failing = repo.epistem_fed(
        &repo.root,
        &hook,
        "{\"hook_event_name\":\"Stop\",\"stop_hook_active\":false}",
    );
    assert_eq!(failing.code, 2, "{failing:?}");
    assert_eq!(failing.stdout, "");
    // The agent is not held a second time, so the report ends by telling it to run the
    // check itself after its fix.
    assert_eq!(failing.stderr, format!("{BAD_CONFIDENCE}{RECHECK_LINE}"));
    // JSON output stays one object.
    let json = repo.epistem(&["check", "--agent-hook", "--format", "json"]);
    assert_eq!(json.code, 2, "{json:?}");
    assert!(json.stderr.starts_with("{\"findings\":["), "{json:?}");
    assert!(
        json.stderr
            .ends_with(",\"errors\":1,\"warnings\":0,\"exempt\":[]}\n"),
        "{json:?}"
    );
    // Standard input that is closed, or that holds no hook input, changes nothing.
    assert_eq!(repo.epistem(&hook).code, 2);
    assert_eq!(repo.epistem_fed(&repo.root, &hook, "not json").code, 2);

    // The agent was already sent back once: report, and let the session end.
    let held = repo.epistem_fed(
        &repo.root,
        &hook,
        "{\"hook_event_name\":\"Stop\",\"stop_hook_active\":true}",
    );
    assert_eq!(held.code, 0, "{held:?}");
    assert_eq!(held.stderr, BAD_CONFIDENCE);
}

#[test]
fn the_agent_hook_run_is_silent_about_warnings_unless_strict() {
    let repo = Repo::new();
    repo.ok(&["init"]);
    repo.record("batch-limit", &command_stem("batch: 100", "2026-11-01"));

    let run = repo.epistem(&["check", "--agent-hook"]);
    assert_eq!(
        (run.code, run.stdout.as_str(), run.stderr.as_str()),
        (0, "", "")
    );
    let strict = repo.epistem(&["check", "--agent-hook", "--strict"]);
    assert_eq!(strict.code, 2, "{strict:?}");
    assert!(
        strict
            .stderr
            .ends_with(&format!("0 errors, 1 warning\n{RECHECK_LINE}")),
        "{strict:?}"
    );
}

#[test]
fn the_agent_hook_run_does_not_fail_where_there_is_nothing_to_check() {
    let repo = Repo::new();
    let hook = ["check", "--agent-hook"];
    // A repository without a store.
    let run = repo.epistem(&hook);
    assert_eq!(
        (run.code, run.stdout.as_str(), run.stderr.as_str()),
        (0, "", "")
    );
    // A directory that is not in a repository. The plain check is an error there.
    let outside = repo.base();
    let run = repo.epistem_in(&outside, &hook);
    assert_eq!(
        (run.code, run.stdout.as_str(), run.stderr.as_str()),
        (0, "", "")
    );
    assert_eq!(repo.epistem_in(&outside, &["check"]).code, 2);
}

#[test]
fn the_agent_hook_run_reports_a_check_that_cannot_run_the_same_way() {
    let (repo, _) = committed_store();
    let hook = ["check", "--agent-hook", "--base", "no-such-branch"];
    let run = repo.epistem(&hook);
    assert_eq!(run.code, 2, "{run:?}");
    assert_eq!(
        run.stderr,
        "epistem: `no-such-branch` does not name a commit\n"
    );
    let held = repo.epistem_fed(&repo.root, &hook, "{\"stop_hook_active\":true}");
    assert_eq!(held.code, 0, "{held:?}");
    assert_eq!(held.stderr, run.stderr);
}

#[test]
fn the_agent_hook_run_does_not_wait_long_for_input_that_never_ends() {
    let (repo, valid) = committed_store();
    repo.write("epistem/batch-limit.md", &broken(&valid));
    let mut command = Command::new(env!("CARGO_BIN_EXE_epistem"));
    command
        .current_dir(&repo.root)
        .args(["check", "--agent-hook"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    repo.isolate(&mut command);
    let started = Instant::now();
    let mut child = command.spawn().unwrap();
    // Held open with nothing written, as a harness that never closes it would.
    let open_input = child.stdin.take().unwrap();

    // The run waits 2 seconds for its input. The rest of the limit is room for a
    // machine that is busy with the other tests.
    let limit = Duration::from_secs(8);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if started.elapsed() > limit {
            child.kill().unwrap();
            panic!("still waiting for standard input");
        }
        thread::sleep(Duration::from_millis(50));
    };
    drop(open_input);
    assert_eq!(status.code(), Some(2));
    // A harness that is slow to write gets the whole wait.
    assert!(started.elapsed() >= Duration::from_secs(2));
}

#[test]
fn list_can_be_limited_to_one_state() {
    let repo = Repo::new();
    repo.ok(&["init"]);
    repo.record("expired", &command_stem("batch: 100", "2026-11-01"));
    repo.record("guess", "");
    repo.record("measured", &command_stem("batch: 100", "2026-12-01"));

    // The listing a session-start hook shows ends by saying where the instructions are.
    assert_eq!(
        repo.ok(&["list", "--state", "needs-recheck"]).stdout,
        "expired  [needs-recheck]  medium  topic of expired\n\
         `epistem show <id>` says how to recheck a record.\n"
    );
    let shown = repo.ok(&["show", "expired"]);
    assert!(
        shown.stdout.starts_with(
            "expired [needs-recheck] confidence: medium\n\
             - stem 1 (command): expired on 2026-11-01: run the command again and pipe its output to `epistem stem refresh expired 1`\n\
             Recheck before relying on it: Run the recheck.\n"
        ),
        "{shown:?}"
    );
    assert_eq!(
        repo.ok(&["list", "--state", "hypothesis"]).stdout,
        "guess  [hypothesis]  medium  topic of guess\n"
    );
    assert_eq!(repo.ok(&["list", "--state", "invalid"]).stdout, "");
    assert_eq!(repo.ok(&["list"]).stdout.lines().count(), 3);
    assert_eq!(repo.epistem(&["list", "--state", "stale"]).code, 2);
}

#[test]
fn a_judgment_older_than_the_evidence_is_an_error() {
    let repo = Repo::new();
    repo.store();
    // The stem was observed on 2026-11-01.
    let text = record_text(
        "batch-limit",
        "medium",
        &command_stem("batch: 100", "2026-12-01"),
    );
    let assessed_on =
        |day: &str| text.replace("recheck = ", &format!("assessed = \"{day}\"\nrecheck = "));

    // `assessed` is optional, and a record without it passes.
    repo.write("epistem/batch-limit.md", &text);
    repo.ok(&["index"]);
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    repo.write("epistem/batch-limit.md", &assessed_on("2026-10-31"));
    let run = repo.epistem(&["check"]);
    assert_eq!(run.code, 1, "{run:?}");
    assert_eq!(
        run.stdout,
        "epistem/batch-limit.md: error: `assessed` is 2026-10-31, before stem 1 (command) was observed on 2026-11-01: judge `confidence` against the stems again, then run `epistem assess batch-limit` [confidence-outdated]\n\
         1 error, 0 warnings\n"
    );
    repo.write("epistem/batch-limit.md", &assessed_on("2026-11-01"));
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    // The date rules apply when the field is there.
    repo.write("epistem/batch-limit.md", &assessed_on("2026-11-16"));
    let run = repo.epistem(&["check"]);
    assert_eq!(
        run.stdout,
        "epistem/batch-limit.md: error: `assessed` is 2026-11-16, more than a day after today (2026-11-14) [record-format]\n\
         1 error, 0 warnings\n"
    );
    repo.write("epistem/batch-limit.md", &assessed_on("last week"));
    let run = repo.epistem(&["check"]);
    assert_eq!(
        run.stdout,
        "epistem/batch-limit.md: error: `assessed` must be a date in YYYY-MM-DD form [record-format]\n\
         1 error, 0 warnings\n"
    );
}

const ANNEX_HOOK_LINE: &str = "git annex pre-commit .";
const HOOK_BLOCK: &str = "# epistem:begin\nepistem check --staged || exit $?\n# epistem:end\n";

#[test]
fn the_git_hook_is_installed_next_to_what_is_there_and_removed_again() {
    let (repo, valid) = committed_store();
    // git-annex has a pre-commit hook of its own.
    repo.ok(&["init"]);
    let hook_path = ".git/hooks/pre-commit";
    let before = repo.read(hook_path);
    assert!(before.contains(ANNEX_HOOK_LINE), "{before}");

    assert_eq!(
        repo.ok(&["hook", "install"]).stdout,
        "added `epistem check --staged` to .git/hooks/pre-commit\n"
    );
    let installed = repo.read(hook_path);
    assert_eq!(
        installed,
        before.replacen('\n', &format!("\n{HOOK_BLOCK}"), 1),
        "the block follows the interpreter line"
    );
    assert_eq!(
        repo.ok(&["hook", "install"]).stdout,
        ".git/hooks/pre-commit already runs `epistem check --staged`\n"
    );
    assert_eq!(repo.read(hook_path), installed);

    // The hook refuses a commit that would record a broken record, although the work
    // tree has it fixed, and lets the fixed one through.
    repo.write("epistem/batch-limit.md", &broken(&valid));
    repo.git(&["add", "epistem/batch-limit.md"]);
    repo.write("epistem/batch-limit.md", &valid);
    let (committed, printed) = repo.commit(&["--message", "break the record"]);
    assert!(!committed);
    assert!(printed.contains(BAD_CONFIDENCE), "{printed}");
    // `git commit --all` commits from an index of its own, which the hook has to read.
    repo.git(&["add", "epistem/batch-limit.md"]);
    repo.write("epistem/batch-limit.md", &broken(&valid));
    let (committed, printed) = repo.commit(&["--all", "--message", "break the record"]);
    assert!(!committed);
    assert!(printed.contains(BAD_CONFIDENCE), "{printed}");
    repo.write(
        "epistem/batch-limit.md",
        &valid.replace("The claim of batch-limit.", "The limit is 100 per batch."),
    );
    let (committed, printed) = repo.commit(&["--all", "--message", "reword the claim"]);
    assert!(committed, "{printed}");

    assert_eq!(
        repo.ok(&["hook", "remove"]).stdout,
        "removed `epistem check --staged` from .git/hooks/pre-commit\n"
    );
    assert_eq!(repo.read(hook_path), before);
    assert_eq!(
        repo.ok(&["hook", "remove"]).stdout,
        ".git/hooks/pre-commit does not run `epistem check --staged` from an epistem block\n"
    );
}

#[test]
fn the_git_hook_is_created_where_git_looks_for_hooks() {
    let repo = Repo::new();
    // No git-annex here, so there is no hook file yet.
    assert_eq!(
        repo.ok(&["hook", "install"]).stdout,
        "created .git/hooks/pre-commit, which runs `epistem check --staged` before each commit\n"
    );
    let hook = repo.root.join(".git/hooks/pre-commit");
    assert_eq!(
        fs::read_to_string(&hook).unwrap(),
        format!("#!/bin/sh\n{HOOK_BLOCK}")
    );
    assert_ne!(
        fs::metadata(&hook).unwrap().permissions().mode() & 0o111,
        0,
        "git runs only an executable hook"
    );
    assert_eq!(
        repo.ok(&["hook", "remove"]).stdout,
        "deleted .git/hooks/pre-commit, which ran nothing else\n"
    );
    assert!(!hook.exists());

    // `core.hooksPath` moves the hooks, and a linked worktree shares them.
    repo.git(&["config", "core.hooksPath", ".githooks"]);
    assert!(
        repo.ok(&["hook", "install"])
            .stdout
            .starts_with("created .githooks/pre-commit")
    );
    assert!(repo.root.join(".githooks/pre-commit").is_file());
    repo.git(&["config", "--unset", "core.hooksPath"]);
    repo.git(&["commit", "--quiet", "--allow-empty", "--message", "first"]);
    let worktree = repo.base().join("worktree");
    repo.git(&["worktree", "add", "--quiet", worktree.to_str().unwrap()]);
    let run = repo.epistem_in(&worktree, &["hook", "install"]);
    assert_eq!(run.code, 0, "{run:?}");
    assert!(hook.is_file(), "{run:?}");
}

#[test]
fn the_git_hook_is_not_added_to_a_file_it_cannot_share() {
    let repo = Repo::new();
    let hook = repo.root.join(".git/hooks/pre-commit");
    let write_hook = |content: &str, mode: u32| {
        fs::write(&hook, content).unwrap();
        fs::set_permissions(&hook, fs::Permissions::from_mode(mode)).unwrap();
    };

    let framework = "#!/usr/bin/env bash\n# File generated by pre-commit: https://pre-commit.com\n# ID: 138fd403232d2ddd5efb44317e38bf03\n";
    write_hook(framework, 0o755);
    let run = repo.epistem(&["hook", "install"]);
    assert_eq!(run.code, 2, "{run:?}");
    assert!(run.stderr.contains("the pre-commit framework"), "{run:?}");
    assert!(
        run.stderr.contains("      entry: epistem check --staged\n"),
        "{run:?}"
    );
    assert_eq!(fs::read_to_string(&hook).unwrap(), framework);

    write_hook("#!/usr/bin/env python3\nprint('checks')\n", 0o755);
    let run = repo.epistem(&["hook", "install"]);
    assert_eq!(run.code, 2, "{run:?}");
    assert!(run.stderr.contains("is not a shell script"), "{run:?}");

    write_hook("#!/bin/sh\nmake lint\n", 0o644);
    let run = repo.epistem(&["hook", "install"]);
    assert_eq!(run.code, 2, "{run:?}");
    assert!(run.stderr.contains("is not executable"), "{run:?}");
    assert_eq!(fs::read_to_string(&hook).unwrap(), "#!/bin/sh\nmake lint\n");
}

#[test]
fn a_git_annex_failure_is_reported_in_one_line() {
    let repo = Repo::new();
    repo.ok(&["init"]);
    let key = repo.add_artifact("sleep-current", b"capture bytes");
    repo.record("sleep-current", &artifact_stem(ARTIFACT, &key));
    repo.commit_all("add an artifact");
    let clone = repo.base().join("clone");
    repo.git(&["clone", "--quiet", ".", clone.to_str().unwrap()]);
    // Stops git-annex from initializing the clone, so `git annex whereis` fails there.
    fs::write(clone.join(".noannex"), "").unwrap();

    let run = repo.epistem_in(&clone, &["check"]);
    assert_eq!(run.code, 2, "{run:?}");
    assert_eq!(run.stderr.lines().count(), 1, "{run:?}");
    assert!(
        run.stderr
            .starts_with("epistem: `git annex whereis --json --json-error-messages -- epistem/.artifacts` failed: "),
        "{run:?}"
    );
    assert!(run.stderr.contains(".noannex"), "{run:?}");
}

/// The line that follows a change of evidence in a record that has a confidence.
fn judge_again(id: &str) -> String {
    format!(
        "Judge the confidence against the stems, then run `epistem assess {id}`, with `--confidence <level>` when the value changes.\n"
    )
}

#[test]
fn a_source_stem_is_added_by_quoting_lines_of_the_file() {
    let repo = Repo::new();
    repo.store();
    // Line 2 needs escapes in a basic TOML string, which is where hand-written stems fail.
    let pattern = r#"ORDER_ID = re.compile(r"^ord-(\d{6})\s*\"?$")"#;
    repo.write(
        "src/orders.py",
        &format!("import re\n    {pattern}\n\ndef parse(text):\n    return ORDER_ID.match(text)\n"),
    );
    repo.git(&["add", "src/orders.py"]);
    repo.ok(&[
        "new",
        "order-id",
        "--topic",
        "the format of an order id",
        "--confidence",
        "high",
        "--recheck",
        "Read the pattern.",
        "--claim",
        "An order id is `ord-` and six digits.",
    ]);

    let added = repo.ok(&[
        "stem",
        "add",
        "order-id",
        "source",
        "path=src/orders.py",
        "lines=2",
    ]);
    assert_eq!(
        added.stdout,
        "added stem 1 (source) to epistem/order-id.md\n"
    );
    let record = repo.read("epistem/order-id.md");
    assert!(
        record.contains(&format!(
            "\n[[stem]]\nprovenance = \"source\"\npath = \"src/orders.py\"\nquote = '{pattern}'\n+++\n"
        )),
        "{record}"
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    // Several lines keep their indentation, and the digest is computed.
    let added = repo.ok(&[
        "stem",
        "add",
        "order-id",
        "source",
        "path=src/orders.py",
        "lines=4-5",
        "sha256=auto",
    ]);
    assert_eq!(
        added.stdout,
        "added stem 2 (source) to epistem/order-id.md\n"
    );
    let record = repo.read("epistem/order-id.md");
    assert!(
        record.contains(
            "quote = '''\ndef parse(text):\n    return ORDER_ID.match(text)\n'''\nsha256 = \""
        ),
        "{record}"
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    let past_the_end = repo.epistem(&[
        "stem",
        "add",
        "order-id",
        "source",
        "path=src/orders.py",
        "lines=9",
    ]);
    assert_eq!(past_the_end.code, 2, "{past_the_end:?}");
    assert_eq!(
        past_the_end.stderr,
        "epistem: `src/orders.py` has 5 lines, fewer than 9\n"
    );
}

#[test]
fn a_command_stem_takes_its_output_from_standard_input() {
    let repo = Repo::new();
    repo.store();
    repo.ok(&[
        "new",
        "git-version",
        "--topic",
        "the git version here",
        "--draft",
    ]);
    let output = "git version 2.56.1\nwith \"quotes\" and a \\ backslash\n";
    let added = repo.epistem_fed(
        &repo.root,
        &["stem", "add", "git-version", "command", "run=git --version"],
        output,
    );
    assert_eq!(added.code, 0, "{added:?}");
    assert_eq!(
        added.stdout,
        "added stem 1 (command) to epistem/git-version.md\n"
    );
    let record = repo.read("epistem/git-version.md");
    assert!(
        record.contains(&format!(
            "\n[[stem]]\nprovenance = \"command\"\nrun = \"git --version\"\noutput = '''\n{output}'''\nobserved = \"2026-11-14\"\nexpires = \"2026-12-14\"\n+++\n"
        )),
        "{record}"
    );

    // epistem does not run the command, so without the output there is no stem.
    let nothing_piped =
        repo.epistem(&["stem", "add", "git-version", "command", "run=git --version"]);
    assert_eq!(nothing_piped.code, 2, "{nothing_piped:?}");
    assert!(
        nothing_piped
            .stderr
            .contains("epistem does not run the command"),
        "{nothing_piped:?}"
    );
    assert_eq!(repo.read("epistem/git-version.md"), record);

    // `output=` and the dates can be given, and `expires` follows `observed`.
    repo.ok(&[
        "stem",
        "add",
        "git-version",
        "command",
        "run=uname",
        "output=Darwin",
        "observed=2026-11-10",
    ]);
    let record = repo.read("epistem/git-version.md");
    assert!(
        record.ends_with(
            "run = \"uname\"\noutput = \"Darwin\"\nobserved = \"2026-11-10\"\nexpires = \"2026-12-10\"\n+++\n"
        ),
        "{record}"
    );
}

#[test]
fn a_stem_that_would_be_invalid_is_not_added() {
    let repo = Repo::new();
    repo.store();
    repo.ok(&[
        "new",
        "policy",
        "--topic",
        "who approves a release",
        "--draft",
    ]);
    let before = repo.read("epistem/policy.md");

    let missing = repo.epistem(&["stem", "add", "policy", "message", "who=Ana", "color=red"]);
    assert_eq!(missing.code, 2, "{missing:?}");
    assert_eq!(
        missing.stderr,
        "epistem: the stem was not added to epistem/policy.md:\n\
         epistem/policy.md: error: stem 1 (message): unknown field `color` [stem-field]\n\
         epistem/policy.md: error: stem 1 (message): missing required field `where` [stem-field]\n\
         epistem/policy.md: error: stem 1 (message): missing required field `quote` [stem-field]\n"
    );
    assert_eq!(repo.read("epistem/policy.md"), before);

    let cases: [(&[&str], &str); 7] = [
        (&["policy", "message", "who"], "write it as name=value"),
        (
            &["policy", "message", "who=a", "who=b"],
            "`who` is given twice",
        ),
        (
            &["policy", "command", "run=x", "output=y", "lines=1"],
            "is for a `source` stem",
        ),
        (
            &["policy", "source", "lines=1"],
            "`lines=` needs `path=<file>`",
        ),
        (
            &["policy", "source", "path=a.txt", "lines=one"],
            "is not a line number",
        ),
        (
            &["policy", "source", "path=../a.txt", "lines=1"],
            "not a path relative to the repository root",
        ),
        (&["absent", "record", "id=policy"], "no record `absent`"),
    ];
    for (arguments, expected) in cases {
        let run = repo.epistem(&[&["stem", "add"], arguments].concat());
        assert_eq!(run.code, 2, "{arguments:?}: {run:?}");
        assert!(run.stderr.contains(expected), "{arguments:?}: {run:?}");
    }
    assert_eq!(repo.read("epistem/policy.md"), before);

    // A measurement's count is written as a number.
    repo.ok(&[
        "stem",
        "add",
        "policy",
        "measurement",
        "instrument=stopwatch",
        "method=one run",
        "value=3 s",
        "uncertainty=1 s",
        "samples=2",
        "by=agent",
    ]);
    assert!(repo.read("epistem/policy.md").contains("\nsamples = 2\n"));
}

/// A committed record whose `command` stem expired: observed 2026-09-01 for 45 days,
/// which is not the period a new stem gets.
fn store_with_an_expired_stem(assessed: Option<&str>) -> Repo {
    let repo = Repo::new();
    repo.store();
    let stem = command_stem("batch: 100", "2026-10-16").replace("2026-11-01", "2026-09-01");
    let mut text = record_text("batch-limit", "medium", &stem);
    if let Some(day) = assessed {
        text = text.replace("recheck = ", &format!("assessed = \"{day}\"\nrecheck = "));
    }
    repo.write("epistem/batch-limit.md", &text);
    repo.ok(&["index"]);
    repo.commit_all("add the record");
    repo
}

#[test]
fn a_recheck_that_finds_the_same_output_needs_no_other_edit() {
    let repo = store_with_an_expired_stem(None);
    let expired = repo.ok(&["check"]);
    assert_eq!(expired.checks(), ["stem-expired"]);
    assert!(
        expired
            .stdout
            .contains("`epistem stem refresh batch-limit 1`"),
        "{expired:?}"
    );

    // A final newline or the lack of one is not a difference.
    let refreshed = repo.epistem_fed(
        &repo.root,
        &["stem", "refresh", "batch-limit"],
        "batch: 100\n",
    );
    assert_eq!(refreshed.code, 0, "{refreshed:?}");
    assert_eq!(
        refreshed.stdout,
        "stem 1 (command): the output is the same as recorded\n\
         `observed` is now 2026-11-14 and `expires` 2026-12-29\n"
    );
    let record = repo.read("epistem/batch-limit.md");
    assert!(
        record.contains(
            "output = \"batch: 100\"\nobserved = \"2026-11-14\"\nexpires = \"2026-12-29\"\n"
        ),
        "{record}"
    );
    assert!(!record.contains("assessed"), "{record}");
    // The dates moved and the evidence is what it was, so nothing asks for a judgment.
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
}

#[test]
fn a_confirming_recheck_also_dates_the_judgment_when_the_record_has_one() {
    let repo = store_with_an_expired_stem(Some("2026-09-01"));
    let refreshed = repo.epistem_fed(
        &repo.root,
        &["stem", "refresh", "batch-limit", "1"],
        "batch: 100",
    );
    assert_eq!(refreshed.code, 0, "{refreshed:?}");
    assert_eq!(
        refreshed.stdout,
        "stem 1 (command): the output is the same as recorded\n\
         `observed` is now 2026-11-14 and `expires` 2026-12-29\n\
         `assessed` is now 2026-11-14: the same evidence supports the same confidence\n"
    );
    assert!(
        repo.read("epistem/batch-limit.md")
            .contains("confidence = \"medium\"\nassessed = \"2026-11-14\"\nrecheck = ")
    );
    // Without that, the judgment would be older than the evidence.
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
}

#[test]
fn a_recheck_that_finds_other_output_changes_nothing_until_it_is_accepted() {
    let repo = store_with_an_expired_stem(Some("2026-09-01"));
    let before = repo.read("epistem/batch-limit.md");
    let arguments = ["stem", "refresh", "batch-limit"];

    let differs = repo.epistem_fed(&repo.root, &arguments, "batch: 50\n");
    assert_eq!(differs.code, 1, "{differs:?}");
    assert_eq!(
        differs.stdout,
        "stem 1 (command): the output differs from the record\n\
         - batch: 100\n\
         + batch: 50\n\
         Nothing was changed. Run it again with `--accept` to record this output.\n"
    );
    assert_eq!(repo.read("epistem/batch-limit.md"), before);

    let accepted = repo.epistem_fed(
        &repo.root,
        &[&arguments[..], &["--accept"]].concat(),
        "batch: 50\n",
    );
    assert_eq!(accepted.code, 0, "{accepted:?}");
    assert!(
        accepted.stdout.ends_with(&format!(
            "`observed` is now 2026-11-14 and `expires` 2026-12-29\n{}{}",
            check_the_claim("batch-limit"),
            judge_again("batch-limit")
        )),
        "{accepted:?}"
    );
    let record = repo.read("epistem/batch-limit.md");
    assert!(
        record.contains("output = '''\nbatch: 50\n'''\n"),
        "{record}"
    );
    assert!(
        record.contains("assessed = \"2026-09-01\""),
        "the judgment is the writer's to date"
    );

    // New evidence has to be judged: the check says so until `assess` records it.
    let unjudged = repo.epistem(&["check"]);
    assert_eq!(unjudged.code, 1, "{unjudged:?}");
    assert_eq!(
        unjudged.checks(),
        ["confidence-outdated", "confidence-unchanged"]
    );
    let assessed = repo.ok(&["assess", "batch-limit", "--confidence", "low"]);
    assert_eq!(
        assessed.stdout,
        "epistem/batch-limit.md: `confidence` is `low` (was `medium`), `assessed` is 2026-11-14\n"
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    let nothing_piped = repo.epistem(&arguments);
    assert_eq!(nothing_piped.code, 2, "{nothing_piped:?}");
    assert!(
        nothing_piped
            .stderr
            .contains("epistem does not run the command"),
        "{nothing_piped:?}"
    );
}

#[test]
fn a_source_stem_is_rechecked_against_its_file_and_quoted_again_from_lines() {
    let repo = Repo::new();
    repo.store();
    repo.write("src/limits.py", "# limits\nMAX_BATCH = 50\n");
    repo.record(
        "batch-limit",
        &source_stem("src/limits.py", "MAX_BATCH = 50"),
    );
    repo.commit_all("add the record");
    let arguments = ["stem", "refresh", "batch-limit"];

    assert_eq!(
        repo.ok(&arguments).stdout,
        "stem 1 (source): `src/limits.py` still matches\n"
    );
    // The same lines quoted again change nothing.
    assert_eq!(
        repo.ok(&[&arguments[..], &["lines=2"]].concat()).stdout,
        "stem 1 (source): those lines of `src/limits.py` are the quote\n"
    );

    repo.write("src/limits.py", "# limits\n\nMAX_BATCH = 80\n");
    let drift = repo.epistem(&arguments);
    assert_eq!(drift.code, 1, "{drift:?}");
    assert_eq!(
        drift.stdout,
        "stem 1 (source): the quote is not in `src/limits.py`\n\
         Nothing was changed. Give `lines=<n>-<m>` to quote the lines as they are now.\n"
    );

    let requoted = repo.ok(&[&arguments[..], &["1", "lines=3"]].concat());
    assert_eq!(
        requoted.stdout,
        format!(
            "stem 1 (source): the quote is replaced\n- MAX_BATCH = 50\n+ MAX_BATCH = 80\n{}{}",
            check_the_claim("batch-limit"),
            judge_again("batch-limit")
        )
    );
    assert!(
        repo.read("epistem/batch-limit.md")
            .contains("quote = \"MAX_BATCH = 80\"\n")
    );
    assert_eq!(repo.epistem(&["check"]).checks(), ["confidence-unchanged"]);
    repo.ok(&["assess", "batch-limit"]);
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
}

#[test]
fn a_digest_is_recorded_again_only_when_accepted() {
    let repo = Repo::new();
    repo.store();
    repo.write("data/table.bin", "first");
    repo.ok(&["new", "table", "--topic", "the lookup table", "--draft"]);
    repo.ok(&[
        "stem",
        "add",
        "table",
        "source",
        "path=data/table.bin",
        "sha256=auto",
    ]);
    // `printf first | shasum -a 256`, and the same for `second`.
    let first = "a7937b64b8caa58f03721bb6bacf5c78cb235febe0e70b1b84cd99541461a08e";
    let second = "16367aacb67a4a017c8da8ab95682ccb390863780f7114dda0a0e0c55644c7c4";
    let recorded = repo.read("epistem/table.md");
    assert!(
        recorded.contains(&format!(
            "path = \"data/table.bin\"\nsha256 = \"{first}\"\n"
        )),
        "{recorded}"
    );

    repo.write("data/table.bin", "second");
    let drift = repo.epistem(&["stem", "refresh", "table"]);
    assert_eq!(drift.code, 1, "{drift:?}");
    assert_eq!(
        drift.stdout,
        format!(
            "stem 1 (source): the SHA-256 of `data/table.bin` is now {second}\n\
             Nothing was changed. Run it again with `--accept` to record the new digest.\n"
        )
    );
    assert_eq!(repo.read("epistem/table.md"), recorded);

    repo.ok(&["stem", "refresh", "table", "--accept"]);
    assert_eq!(
        repo.read("epistem/table.md"),
        recorded.replace(first, second)
    );
    assert_eq!(
        repo.ok(&["stem", "refresh", "table"]).stdout,
        "stem 1 (source): `data/table.bin` still matches\n"
    );
}

#[test]
fn the_stem_to_refresh_has_to_be_one_that_a_command_can_recheck() {
    let repo = Repo::new();
    repo.store();
    repo.write("src/limits.py", "MAX_BATCH = 50\n");
    let stems = format!(
        "{}{}\n[[stem]]\nprovenance = \"record\"\nid = \"other\"\n",
        source_stem("src/limits.py", "MAX_BATCH = 50"),
        command_stem("batch: 100", "2026-12-01")
    );
    repo.record("batch-limit", &stems);
    repo.record("other", "");

    let cases: [(&[&str], &str); 9] = [
        (&["batch-limit"], "give the number of one (1, 2)"),
        (
            &["batch-limit", "3"],
            "stem 3 (record) cannot be refreshed by a command",
        ),
        (&["batch-limit", "4"], "the record has no stem 4"),
        (&["batch-limit", "0"], "the record has no stem 0"),
        (&["batch-limit", "2", "lines=1"], "is for a `source` stem"),
        (&["batch-limit", "1", "lines=x"], "is not a line number"),
        (
            &["batch-limit", "one"],
            "is not a stem number or `lines=<n>-<m>`",
        ),
        (&["batch-limit", "1", "2"], "repeats an argument"),
        (&["other"], "no `command` or `source` stem to refresh"),
    ];
    for (arguments, expected) in cases {
        let run = repo.epistem(&[&["stem", "refresh"], arguments].concat());
        assert_eq!(run.code, 2, "{arguments:?}: {run:?}");
        assert!(run.stderr.contains(expected), "{arguments:?}: {run:?}");
    }
    assert_eq!(
        repo.ok(&["stem", "refresh", "batch-limit", "1"]).stdout,
        "stem 1 (source): `src/limits.py` still matches\n"
    );
}

#[test]
fn assess_dates_the_judgment_and_can_change_the_confidence() {
    let mut repo = Repo::new();
    repo.store();
    repo.record("batch-limit", "");
    let before = repo.read("epistem/batch-limit.md");
    // The digest of a record with no stems: the start of the SHA-256 of nothing.
    let judged = "judged = \"e3b0c44298fc1c14\"\n";

    assert_eq!(
        repo.ok(&["assess", "batch-limit"]).stdout,
        "epistem/batch-limit.md: `confidence` stays `medium`, `assessed` is 2026-11-14\n"
    );
    assert_eq!(
        repo.read("epistem/batch-limit.md"),
        before.replace(
            "confidence = \"medium\"\n",
            &format!("confidence = \"medium\"\nassessed = \"2026-11-14\"\n{judged}")
        ),
        "only the two new lines differ"
    );

    // A later day replaces the date where it stands.
    repo.today = "2026-11-20".to_owned();
    assert_eq!(
        repo.ok(&["assess", "batch-limit", "--confidence", "high"])
            .stdout,
        "epistem/batch-limit.md: `confidence` is `high` (was `medium`), `assessed` is 2026-11-20\n"
    );
    assert_eq!(
        repo.read("epistem/batch-limit.md"),
        before.replace(
            "confidence = \"medium\"\n",
            &format!("confidence = \"high\"\nassessed = \"2026-11-20\"\n{judged}")
        )
    );
    let absent = repo.epistem(&["assess", "absent"]);
    assert_eq!(absent.code, 2, "{absent:?}");
    assert!(absent.stderr.contains("no record `absent`"), "{absent:?}");
}

#[test]
fn list_shows_the_records_that_cite_a_file() {
    let repo = Repo::new();
    repo.ok(&["init"]);
    repo.write("src/limits.py", "MAX_BATCH = 50\n");
    repo.write("src/other.py", "x = 1\n");
    repo.record(
        "batch-limit",
        &source_stem("src/limits.py", "MAX_BATCH = 50"),
    );
    repo.record("guess", "");
    // A `path` on a stem of another provenance is not a citation of the file.
    let stray =
        command_stem("x = 1", "2026-12-01").replace("run = ", "path = \"src/other.py\"\nrun = ");
    repo.record("stray", &stray);
    let key = repo.add_artifact("sleep-current", b"capture bytes");
    repo.record("sleep-current", &artifact_stem(ARTIFACT, &key));

    let limit = "batch-limit  [supported]  medium  topic of batch-limit\n";
    assert_eq!(repo.ok(&["list", "--cites", "src/limits.py"]).stdout, limit);
    assert_eq!(
        repo.ok(&["list", "--cites", "./src/limits.py"]).stdout,
        limit
    );
    // From a subdirectory, a path is read as the shell would read it.
    let from_src = repo.epistem_in(&repo.root.join("src"), &["list", "--cites", "limits.py"]);
    assert_eq!(from_src.stdout, limit);
    let absolute = repo.root.join("src/limits.py");
    assert_eq!(
        repo.ok(&["list", "--cites", absolute.to_str().unwrap()])
            .stdout,
        limit
    );

    // An artifact, by its path in the repository or as a stem cites it.
    let capture = "sleep-current  [supported]  medium  topic of sleep-current\n";
    assert_eq!(repo.ok(&["list", "--cites", ARTIFACT_PATH]).stdout, capture);
    assert_eq!(repo.ok(&["list", "--cites", ARTIFACT]).stdout, capture);

    assert_eq!(repo.ok(&["list", "--cites", "src/other.py"]).stdout, "");
    assert_eq!(repo.ok(&["list", "--cites", "src"]).stdout, "");
    assert_eq!(
        repo.ok(&["list", "--cites", "src/limits.py", "--state", "hypothesis"])
            .stdout,
        ""
    );
}

#[test]
fn a_hypothesis_is_recorded_in_one_command() {
    let repo = Repo::new();
    repo.store();
    let created = repo.ok(&[
        "new",
        "retry-cause",
        "--topic",
        "why uploads are retried",
        "--confidence",
        "low",
        "--recheck",
        "Read the upload log of a failed job.",
        "--claim",
        "Uploads are retried because the token expires mid-transfer.",
        "--reason",
        "Low: inferred from one log line, not reproduced.",
    ]);
    assert!(
        created
            .stdout
            .starts_with("created epistem/retry-cause.md\nlisted it in AGENTS.md\n"),
        "{created:?}"
    );
    assert!(repo.read("epistem/retry-cause.md").ends_with(
        "+++\n\nUploads are retried because the token expires mid-transfer.\n\nLow: inferred from one log line, not reproduced.\n"
    ));
    // Nothing is left to fill in, and the block already lists the record.
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    assert_eq!(
        repo.ok(&["list"]).stdout,
        "retry-cause  [hypothesis]  low  why uploads are retried\n"
    );

    // The reason is the paragraph after the claim. Only a draft may leave the claim out,
    // so only there is a reason without one refused for that alone.
    let alone = repo.epistem(&["new", "other", "--topic", "t", "--draft", "--reason", "r"]);
    assert_eq!(alone.code, 2, "{alone:?}");
    assert!(
        alone.stderr.starts_with(
            "error: the following required arguments were not provided:\n  --claim <CLAIM>\n\nUsage: "
        ),
        "{alone:?}"
    );
    assert!(!repo.root.join("epistem/other.md").exists());
}

#[test]
fn front_matter_that_does_not_parse_says_how_to_write_the_text() {
    let repo = Repo::new();
    repo.store();
    let stem = "\n[[stem]]\nprovenance = \"source\"\npath = \"src/a.py\"\nquote = \"re.compile(r\"^ord-(\\d{6})\")\"\n";
    repo.write("epistem/order-id.md", &record_text("order-id", "low", stem));
    let run = repo.epistem(&["check"]);
    assert_eq!(run.code, 1, "{run:?}");
    let finding = run.stdout.lines().next().unwrap();
    assert!(
        finding.starts_with(
            "epistem/order-id.md: error: the front matter is not valid TOML at line 10: "
        ),
        "{finding}"
    );
    assert!(
        finding.ends_with(
            ". Text with quotes or backslashes goes in a literal string, '...' on one line or '''...''' over several, and `epistem stem add` writes a stem for you [record-format]"
        ),
        "{finding}"
    );
}

#[test]
fn artifact_add_writes_the_path_and_key_into_a_stem() {
    let repo = Repo::new();
    repo.ok(&["init"]);
    let measurement = artifact_stem("X", "Y").replace("artifact = \"X\"\nkey = \"Y\"\n", "");
    repo.record("sleep-current", &measurement);
    let source = repo.base().join("capture.bin");
    fs::write(&source, b"capture bytes").unwrap();
    let source = source.to_str().unwrap();
    let add = ["artifact", "add", source, "--record", "sleep-current"];

    let no_such_stem = repo.epistem(&[&add[..], &["--stem", "2"]].concat());
    assert_eq!(no_such_stem.code, 2, "{no_such_stem:?}");
    assert!(
        no_such_stem.stderr.contains("has no stem 2"),
        "{no_such_stem:?}"
    );
    assert!(
        fs::symlink_metadata(repo.root.join(ARTIFACT_PATH)).is_err(),
        "nothing is annexed for a stem that is not there"
    );

    let added = repo.ok(&[&add[..], &["--stem", "1"]].concat());
    let key = key_in(&added.stdout);
    assert_eq!(
        added.stdout,
        format!(
            "artifact = \"{ARTIFACT}\"\nkey = \"{key}\"\nwrote them into stem 1 of epistem/sleep-current.md\n"
        )
    );
    assert!(repo.read("epistem/sleep-current.md").contains(&format!(
        "observed = \"2026-11-14\"\nartifact = \"{ARTIFACT}\"\nkey = \"{key}\"\n+++\n"
    )));
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    // Again, with the content already there: the same lines, and the stem as it was.
    let again = repo.ok(&[&add[..], &["--stem", "1"]].concat());
    assert_eq!(again.stdout, added.stdout);
}

#[test]
fn artifact_add_takes_a_path_from_the_repository_root_in_any_directory() {
    let repo = Repo::new();
    repo.ok(&["init"]);
    let measurement = artifact_stem("X", "Y").replace("artifact = \"X\"\nkey = \"Y\"\n", "");
    repo.record("sleep-current", &measurement);
    repo.add_artifact("sleep-current", b"capture bytes");
    // The path that `epistem check` prints for an artifact that no stem cites.
    let uncited = repo.ok(&["check"]);
    let hint = format!("`epistem artifact add {ARTIFACT_PATH} --stem <n>`");
    assert!(uncited.stdout.contains(&hint), "{uncited:?}");

    repo.write("docs/notes.txt", "notes\n");
    let added = repo.epistem_in(
        &repo.root.join("docs"),
        &["artifact", "add", ARTIFACT_PATH, "--stem", "1"],
    );
    assert_eq!(added.code, 0, "{added:?}");
    assert!(
        added
            .stdout
            .ends_with("wrote them into stem 1 of epistem/sleep-current.md\n"),
        "{added:?}"
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
}

#[test]
fn new_asks_for_what_a_record_needs_before_it_writes_anything() {
    let repo = Repo::new();
    repo.store();
    let complete = [
        "new",
        "retry-cause",
        "--topic",
        "why uploads are retried",
        "--confidence",
        "low",
        "--recheck",
        "Read the upload log of a failed job.",
        "--claim",
        "Uploads are retried because the token expires mid-transfer.",
    ];
    // Leaving out any one of the three is a usage error, and no file is left behind
    // for the writer to open and repair.
    for left_out in ["--confidence", "--recheck", "--claim"] {
        let position = complete.iter().position(|part| *part == left_out).unwrap();
        let mut arguments = complete.to_vec();
        arguments.drain(position..position + 2);
        let run = repo.epistem(&arguments);
        assert_eq!(run.code, 2, "{left_out}: {run:?}");
        assert!(run.stderr.contains(left_out), "{left_out}: {run:?}");
        assert!(!repo.root.join("epistem/retry-cause.md").exists());
    }
    // A stem with empty fields is something to fill in by hand, which is a draft.
    let stem = repo.epistem(&[&complete[..], &["--stem", "command"]].concat());
    assert_eq!(stem.code, 2, "{stem:?}");
    assert!(stem.stderr.contains("--draft"), "{stem:?}");
    assert!(!repo.root.join("epistem/retry-cause.md").exists());

    let created = repo.ok(&complete);
    assert_eq!(
        created.stdout,
        "created epistem/retry-cause.md\n\
         listed it in AGENTS.md\n\
         Add evidence with `epistem stem add retry-cause <provenance> name=value...`.\n"
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    // `--draft` writes the skeleton, with what was not given left empty.
    let draft = repo.ok(&[
        "new",
        "half-done",
        "--topic",
        "a draft",
        "--draft",
        "--stem",
        "command",
    ]);
    assert_eq!(
        draft.stdout,
        "created epistem/half-done.md\n\
         listed it in AGENTS.md\n\
         Fill in what `epistem check` reports as empty or missing. In the body, the claim\n\
         comes first and the reason for the confidence after it.\n\
         `epistem stem add half-done <provenance> name=value...` adds evidence.\n"
    );
    let skeleton = repo.read("epistem/half-done.md");
    assert!(
        skeleton.contains(
            "confidence = \"\"\nrecheck = \"\"\n\n[[stem]]\nprovenance = \"command\"\nrun = \"\"\n"
        ),
        "{skeleton}"
    );
    assert_eq!(repo.epistem(&["check"]).code, 1);
}

#[test]
fn only_the_listing_of_stale_records_ends_with_the_pointer() {
    let repo = Repo::new();
    repo.ok(&["init"]);
    repo.record("guess", "");
    repo.record("measured", &command_stem("batch: 100", "2026-12-01"));
    // No stale record: nothing at all, so a session-start hook adds nothing.
    assert_eq!(repo.ok(&["list", "--state", "needs-recheck"]).stdout, "");
    assert_eq!(
        repo.ok(&["list"]).stdout.lines().count(),
        2,
        "the full listing has no pointer"
    );

    repo.write("src/limits.py", "MAX_BATCH = 80\n");
    repo.record("drifted", &source_stem("src/limits.py", "MAX_BATCH = 50"));
    assert_eq!(
        repo.ok(&["list", "--state", "needs-recheck"]).stdout,
        "drifted  [needs-recheck]  medium  topic of drifted\n\
         `epistem show <id>` says how to recheck a record.\n"
    );
    assert_eq!(repo.ok(&["list"]).stdout.lines().count(), 3);
    // And `show` gives the instruction that `check` gives.
    let shown = repo.ok(&["show", "drifted"]);
    assert!(
        shown.stdout.starts_with(
            "drifted [needs-recheck] confidence: medium\n\
             - stem 1 (source): the quote is not in `src/limits.py`: quote the file again with `epistem stem refresh drifted 1 lines=<n>-<m>`\n"
        ),
        "{shown:?}"
    );
}

/// A store with one complete record `r` and no stems, not yet committed.
#[track_caller]
fn store_with_r() -> Repo {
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
fn annexed_store_with_r() -> Repo {
    let repo = store_with_r();
    repo.ok(&["init"]);
    repo
}

#[test]
fn text_added_to_a_quoted_line_of_code_is_drift_and_prose_can_be_wrapped_again() {
    let repo = store_with_r();
    repo.write("src/limits.py", "MAX_BATCH = 50\n");
    repo.write(
        "docs/limits.md",
        "A batch holds at most 50 jobs,\nand a window is 10 seconds.\n",
    );
    repo.git(&["add", "src", "docs"]);
    repo.ok(&[
        "stem",
        "add",
        "r",
        "source",
        "path=src/limits.py",
        "lines=1",
    ]);
    repo.ok(&[
        "stem",
        "add",
        "r",
        "source",
        "path=docs/limits.md",
        "lines=1-2",
    ]);
    let clean = "0 errors, 0 warnings\n";
    assert_eq!(repo.ok(&["check"]).stdout, clean);

    // Indentation in the code and other line breaks in the prose change nothing.
    repo.write("src/limits.py", "if True:\n    MAX_BATCH = 50\n");
    repo.write(
        "docs/limits.md",
        "A batch holds at most\n50 jobs, and a window is\n10 seconds.\n",
    );
    assert_eq!(repo.ok(&["check"]).stdout, clean);

    let drift = |stem: usize, path: &str, what: &str| {
        format!(
            "epistem/r.md: error: stem {stem} (source): the quote is {what} `{path}`: quote the file again with `epistem stem refresh r {stem} lines=<n>-<m>` [source-drift]\n1 error, 0 warnings\n"
        )
    };
    let code = [
        ("MAX_BATCH = 50 if FAST else 5\n", "not whole lines of"),
        ("MAX_BATCH = 500\n", "not in"),
        ("OLD_MAX_BATCH = 50\n", "not in"),
    ];
    for (text, what) in code {
        repo.write("src/limits.py", text);
        let run = repo.epistem(&["check"]);
        assert_eq!(run.code, 1, "{text:?}: {run:?}");
        assert_eq!(run.stdout, drift(1, "src/limits.py", what), "{text:?}");
    }
    repo.write("src/limits.py", "MAX_BATCH = 50\n");

    // In the prose a number that grew is drift as well.
    repo.write(
        "docs/limits.md",
        "A batch holds at most 500 jobs,\nand a window is 10 seconds.\n",
    );
    let run = repo.epistem(&["check"]);
    assert_eq!(run.code, 1, "{run:?}");
    assert_eq!(run.stdout, drift(2, "docs/limits.md", "not in"));
}

#[test]
fn a_quote_that_is_in_its_file_twice_is_pointed_out() {
    let repo = store_with_r();
    repo.write(
        "config.ini",
        "[download]\nretries = 3\n[upload]\nretries = 3\n",
    );
    repo.git(&["add", "config.ini"]);
    let twice = repo.ok(&["stem", "add", "r", "source", "path=config.ini", "lines=2"]);
    assert_eq!(
        twice.stdout,
        "added stem 1 (source) to epistem/r.md\n\
         The quote is in `config.ini` 2 times: quote more lines, so that the stem names one place.\n"
    );
    // With the line above it the quote names one place.
    let once = repo.ok(&["stem", "refresh", "r", "1", "lines=1-2"]);
    assert!(!once.stdout.contains("times"), "{once:?}");
    let record = repo.read("epistem/r.md");
    assert!(
        record.contains("quote = '''\n[download]\nretries = 3\n'''"),
        "{record}"
    );
}

const JUDGE_AGAIN: &str = "Judge the confidence against the stems, then run `epistem assess r`, with `--confidence <level>` when the value changes.\n";

#[test]
fn a_judgment_does_not_cover_a_stem_added_after_it() {
    // No commit holds the record, so only its digest says which stems were judged.
    let repo = store_with_r();
    repo.ok(&["stem", "add", "r", "command", "run=x", "output=a"]);
    repo.ok(&["assess", "r"]);
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    let added = repo.ok(&["stem", "add", "r", "command", "run=y", "output=b"]);
    assert_eq!(
        added.stdout,
        format!("added stem 2 (command) to epistem/r.md\n{JUDGE_AGAIN}")
    );
    let unjudged = repo.epistem(&["check"]);
    assert_eq!(unjudged.code, 1, "{unjudged:?}");
    assert_eq!(
        unjudged.stdout,
        "epistem/r.md: error: its stems changed after `confidence` (`low`) was judged, since `judged` does not match them: judge the confidence against the stems again, then run `epistem assess r`, with `--confidence <level>` when the value changes [confidence-unchanged]\n\
         1 error, 0 warnings\n"
    );
    // A stem that is taken out again leaves the stems that were judged.
    repo.ok(&["stem", "remove", "r", "2"]);
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    repo.ok(&["stem", "add", "r", "command", "run=y", "output=b"]);
    repo.ok(&["assess", "r"]);
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
}

#[test]
fn a_recheck_of_one_stem_does_not_date_a_judgment_that_another_stem_follows() {
    let mut repo = store_with_r();
    repo.today = "2026-11-01".to_owned();
    repo.ok(&["stem", "add", "r", "command", "run=x", "output=a"]);
    repo.ok(&["assess", "r"]);
    repo.commit_all("a judged record");
    repo.today = TODAY.to_owned();
    repo.ok(&["stem", "add", "r", "command", "run=y", "output=b"]);
    let both = ["confidence-outdated", "confidence-unchanged"];
    assert_eq!(repo.epistem(&["check"]).checks(), both);

    // Stem 1 holds what it held when the record was judged. Stem 2 was never judged.
    let confirmed = repo.epistem_fed(&repo.root, &["stem", "refresh", "r", "1"], "a\n");
    assert_eq!(confirmed.code, 0, "{confirmed:?}");
    assert_eq!(
        confirmed.stdout,
        "stem 1 (command): the output is the same as recorded\n\
         `observed` is now 2026-11-14 and `expires` 2026-12-14\n"
    );
    assert!(
        repo.read("epistem/r.md")
            .contains("assessed = \"2026-11-01\"\n")
    );
    assert_eq!(repo.epistem(&["check"]).checks(), both);

    repo.ok(&["assess", "r"]);
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    // Now the judgment covers both stems, and a recheck that confirms one moves its date.
    repo.today = "2026-11-20".to_owned();
    let later = repo.epistem_fed(&repo.root, &["stem", "refresh", "r", "2"], "b\n");
    assert!(
        later.stdout.ends_with(
            "`assessed` is now 2026-11-20: the same evidence supports the same confidence\n"
        ),
        "{later:?}"
    );
}

#[test]
fn a_file_that_changed_outside_the_quoted_lines_is_new_evidence_for_its_digest() {
    let repo = store_with_r();
    repo.write("notes.txt", "first\nsecond\n");
    repo.git(&["add", "notes.txt"]);
    repo.ok(&[
        "stem",
        "add",
        "r",
        "source",
        "path=notes.txt",
        "lines=1",
        "sha256=auto",
    ]);
    repo.ok(&["assess", "r"]);
    repo.commit_all("a judged record");
    let judged = repo.read("epistem/r.md");

    repo.write("notes.txt", "first\nthird\n");
    let quoted = repo.ok(&["stem", "refresh", "r", "1", "lines=1"]);
    assert_eq!(
        quoted.stdout,
        format!(
            "stem 1 (source): those lines of `notes.txt` are the quote\n\
             Check that the claim in the body of epistem/r.md still holds with this evidence, and correct it if it does not.\n\
             {JUDGE_AGAIN}"
        )
    );
    let now = repo.read("epistem/r.md");
    assert_ne!(now, judged);
    assert!(now.contains("assessed = \"2026-11-14\"\n"), "{now}");
    assert_eq!(repo.epistem(&["check"]).checks(), ["confidence-unchanged"]);
}

#[test]
fn an_error_that_a_write_only_moves_does_not_block_the_write() {
    let repo = store_with_r();
    repo.write("a.txt", "one\n");
    repo.write("b.txt", "two\n");
    repo.git(&["add", "a.txt", "b.txt"]);
    repo.ok(&["stem", "add", "r", "source", "path=a.txt", "lines=1"]);
    repo.ok(&["stem", "add", "r", "source", "path=b.txt", "lines=1"]);
    repo.write("b.txt", "three\n");
    let stale = |stem: usize| {
        format!(
            "epistem/r.md: error: stem {stem} (source): the quote is not in `b.txt`: quote the file again with `epistem stem refresh r {stem} lines=<n>-<m>` [source-drift]\n1 error, 0 warnings\n"
        )
    };
    assert_eq!(repo.epistem(&["check"]).stdout, stale(2));

    // Stem 2 becomes stem 1, and its error is not a new one.
    let removed = repo.ok(&["stem", "remove", "r", "1"]);
    assert!(
        removed
            .stdout
            .starts_with("removed stem 1 (source) from epistem/r.md\n"),
        "{removed:?}"
    );
    assert_eq!(repo.epistem(&["check"]).stdout, stale(1));
    // A stem with a fault of its own is still refused beside it.
    let before = repo.read("epistem/r.md");
    let refused = repo.epistem(&["stem", "add", "r", "source", "path=a.txt", "quote=two"]);
    assert_eq!(refused.code, 2, "{refused:?}");
    assert_eq!(
        refused.stderr,
        "epistem: the stem was not added to epistem/r.md:\n\
         epistem/r.md: error: stem 2 (source): the quote is not in `a.txt` [source-drift]\n"
    );
    assert_eq!(repo.read("epistem/r.md"), before);
}

#[test]
fn a_record_over_its_size_limit_is_cut_in_steps() {
    let repo = store_with_r();
    let long = |words: usize| "word ".repeat(words).trim_end().to_owned();
    let text = record_text("big", "low", "")
        .replace("The claim of big.", &long(900))
        .replace("The reason for the confidence.", &long(200));
    repo.write("epistem/big.md", &text);
    repo.ok(&["index"]);
    let over = |run: &Run| {
        assert_eq!(run.checks(), ["budget"], "{run:?}");
        run.stdout.clone()
    };
    let first = over(&repo.epistem(&["check"]));

    // Still over the limit, and smaller: the same error with another size.
    repo.ok(&["revise", "big", "--reason", "Low: a guess."]);
    let second = over(&repo.epistem(&["check"]));
    assert_ne!(second, first);
    repo.ok(&["revise", "big", "--claim", "A short claim."]);
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
}

#[test]
fn assess_does_not_take_a_record_over_its_size_limit() {
    let repo = store_with_r();
    let base = record_text("full", "low", "");
    // The two lines that `assess` writes are about 50 bytes.
    let padding = "x".repeat(4090 - base.len());
    let text = base.replace(
        "The claim of full.",
        &format!("The claim of full. {padding}"),
    );
    assert_eq!(text.len(), 4091);
    repo.write("epistem/full.md", &text);
    repo.ok(&["index"]);
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    let refused = repo.epistem(&["assess", "full"]);
    assert_eq!(refused.code, 2, "{refused:?}");
    assert!(
        refused.stderr.starts_with(
            "epistem: epistem/full.md was not assessed:\nepistem/full.md: error: the file is 41"
        ),
        "{refused:?}"
    );
    assert!(
        refused
            .stderr
            .ends_with("over the limit of 4096 [budget]\n")
    );
    assert_eq!(repo.read("epistem/full.md"), text);
}

#[test]
fn a_cited_file_that_moved_gets_advice_that_can_be_followed() {
    let repo = store_with_r();
    repo.write("src/limits.py", "MAX_BATCH = 50\n");
    repo.git(&["add", "src"]);
    repo.ok(&[
        "stem",
        "add",
        "r",
        "source",
        "path=src/limits.py",
        "lines=1",
    ]);
    repo.git(&["mv", "src/limits.py", "src/config.py"]);
    let moved = repo.epistem(&["check"]);
    assert_eq!(
        moved.stdout,
        "epistem/r.md: error: stem 1 (source): `src/limits.py` does not exist: if the file moved, add a stem that cites it where it is now, then remove this one with `epistem stem remove r 1` [source-drift]\n\
         1 error, 0 warnings\n"
    );
    repo.ok(&[
        "stem",
        "add",
        "r",
        "source",
        "path=src/config.py",
        "lines=1",
    ]);
    repo.ok(&["stem", "remove", "r", "1"]);
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
}

#[test]
fn a_block_is_not_written_inside_a_code_fence_that_is_never_closed() {
    let repo = Repo::new();
    let open = "# Agents\n\nRun this first:\n\n```sh\nmake check\n";
    repo.write("AGENTS.md", open);
    let refused = repo.epistem(&["init"]);
    assert_eq!(refused.code, 2, "{refused:?}");
    assert_eq!(
        refused.stderr,
        "epistem: AGENTS.md has a code fence, opened on line 5, that is never closed, and the block would be written inside it: close the fence\n"
    );
    assert_eq!(repo.read("AGENTS.md"), open);

    // With the fence closed, the same command finishes what it started.
    repo.write("AGENTS.md", &format!("{open}```\n"));
    repo.ok(&["init"]);
    assert_eq!(repo.read("AGENTS.md").matches("epistem:begin").count(), 1);
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    // A fence that is opened above the block later hides it, and the finding says so.
    // Tildes, since the backticks further down would close a fence of backticks.
    let hidden = format!("~~~\nan example\n\n{}", repo.read("AGENTS.md"));
    repo.write("AGENTS.md", &hidden);
    let run = repo.epistem(&["check"]);
    assert_eq!(run.code, 1, "{run:?}");
    assert_eq!(
        run.stdout,
        "AGENTS.md: error: there is no epistem block outside the code fence that is opened on line 1 and never closed: close the fence, delete any block inside it, then run `epistem index` [index-block]\n\
         1 error, 0 warnings\n"
    );
    let index = repo.epistem(&["index"]);
    assert_eq!(index.code, 2, "{index:?}");
    assert_eq!(repo.read("AGENTS.md"), hidden);
}

#[test]
fn the_staged_check_reads_the_block_through_a_symbolic_link() {
    let repo = store_with_r();
    fs::rename(repo.root.join("AGENTS.md"), repo.root.join("CLAUDE.md")).unwrap();
    std::os::unix::fs::symlink("CLAUDE.md", repo.root.join("AGENTS.md")).unwrap();
    repo.git(&["add", "--all"]);
    let clean = "0 errors, 0 warnings\n";
    assert_eq!(repo.ok(&["check"]).stdout, clean);
    assert_eq!(repo.ok(&["check", "--staged"]).stdout, clean);

    // A record is added and staged without the file that holds the block.
    repo.ok(&[
        "new",
        "other",
        "--topic",
        "another topic",
        "--confidence",
        "low",
        "--recheck",
        "c",
        "--claim",
        "C.",
    ]);
    repo.git(&["add", "epistem"]);
    let staged = repo.epistem(&["check", "--staged"]);
    assert_eq!(staged.code, 1, "{staged:?}");
    assert_eq!(
        staged.stdout,
        "AGENTS.md: error: the staged block does not match the staged records, and the block in the work tree does: run `git add CLAUDE.md` [index-block]\n\
         1 error, 0 warnings\n"
    );
    repo.git(&["add", "CLAUDE.md"]);
    assert_eq!(repo.ok(&["check", "--staged"]).stdout, clean);
}

#[test]
fn the_staged_check_reads_files_that_a_sparse_checkout_leaves_out() {
    let repo = store_with_r();
    repo.write("docs/guide.md", "# Guide\n\nA short doc.\n");
    repo.write("src/limits.py", "MAX_BATCH = 50\n");
    repo.git(&["add", "docs", "src"]);
    repo.ok(&[
        "stem",
        "add",
        "r",
        "source",
        "path=src/limits.py",
        "lines=1",
    ]);
    repo.commit_all("a store, a doc, and a cited file");
    // What a sparse checkout does to the paths it leaves out of the work tree.
    repo.git(&[
        "update-index",
        "--skip-worktree",
        "docs/guide.md",
        "src/limits.py",
        "epistem/r.md",
        "AGENTS.md",
    ]);
    assert_eq!(
        repo.ok(&["check", "--staged"]).stdout,
        "0 errors, 0 warnings\n"
    );
}

#[test]
fn a_file_inside_a_submodule_cannot_be_cited() {
    let repo = store_with_r();
    let git_in = |dir: &Path, args: &[&str]| {
        let mut command = Command::new("git");
        command.arg("-C").arg(dir).args(args);
        repo.isolate(&mut command);
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    let sdk = repo.base().join("sdk");
    fs::create_dir(&sdk).unwrap();
    git_in(&sdk, &["init", "--quiet", "--initial-branch=main"]);
    fs::write(sdk.join("limits.h"), "#define MAX_BATCH 50\n").unwrap();
    git_in(&sdk, &["add", "limits.h"]);
    git_in(&sdk, &["commit", "--quiet", "--message", "limits"]);
    repo.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "--quiet",
        "add",
        sdk.to_str().unwrap(),
        "vendor/sdk",
    ]);

    let before = repo.read("epistem/r.md");
    let refused = repo.epistem(&[
        "stem",
        "add",
        "r",
        "source",
        "path=vendor/sdk/limits.h",
        "lines=1",
    ]);
    assert_eq!(refused.code, 2, "{refused:?}");
    assert!(
        refused.stderr.starts_with(
            "epistem: the stem was not added to epistem/r.md: `vendor/sdk/limits.h` cannot be in a commit of this repository: git says \""
        ),
        "{refused:?}"
    );
    assert_eq!(repo.read("epistem/r.md"), before);
}

#[test]
fn check_asks_git_once_which_cited_files_it_ignores() {
    let repo = store_with_r();
    repo.write("src/a.rs", "let a = 1;\n");
    repo.write("src/b.rs", "let b = 2;\n");
    repo.write("notes/kept.txt", "a fact\n");
    repo.git(&["add", "src", "notes"]);
    for path in ["src/a.rs", "notes/kept.txt", "src/b.rs", "src/a.rs"] {
        repo.ok(&[
            "stem",
            "add",
            "r",
            "source",
            &format!("path={path}"),
            "lines=1",
        ]);
    }
    repo.write(".gitignore", "notes/\n");
    repo.git(&["rm", "--quiet", "--cached", "notes/kept.txt"]);

    let trace = repo.base().join("trace");
    let run = repo.epistem_with(&["check"], &[("GIT_TRACE", trace.to_str().unwrap())]);
    assert_eq!(run.code, 1, "{run:?}");
    assert_eq!(
        run.stdout,
        "epistem/r.md: error: stem 2 (source): `notes/kept.txt` is ignored by git, so no commit can hold it [stem-field]\n\
         1 error, 0 warnings\n"
    );
    let asked = fs::read_to_string(&trace)
        .unwrap()
        .lines()
        .filter(|line| line.contains("check-ignore"))
        .count();
    assert_eq!(asked, 1);
}

#[test]
fn a_cited_file_that_git_refuses_does_not_hide_the_others() {
    let repo = store_with_r();
    let git_in = |dir: &Path, args: &[&str]| {
        let mut command = Command::new("git");
        command.arg("-C").arg(dir).args(args);
        repo.isolate(&mut command);
        assert!(command.output().unwrap().status.success(), "git {args:?}");
    };
    let sdk = repo.base().join("sdk");
    fs::create_dir(&sdk).unwrap();
    git_in(&sdk, &["init", "--quiet", "--initial-branch=main"]);
    fs::write(sdk.join("limits.h"), "#define MAX_BATCH 50\n").unwrap();
    git_in(&sdk, &["add", "limits.h"]);
    git_in(&sdk, &["commit", "--quiet", "--message", "limits"]);
    repo.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "--quiet",
        "add",
        sdk.to_str().unwrap(),
        "vendor/sdk",
    ]);
    repo.write(".gitignore", "ignored.txt\n");
    repo.write("ignored.txt", "a fact\n");
    repo.write("kept.txt", "a fact\n");
    repo.git(&["add", "kept.txt"]);

    // No command writes such stems, so the record is written by hand.
    let stem = |path: &str, quote: &str| {
        format!("\n[[stem]]\nprovenance = \"source\"\npath = \"{path}\"\nquote = \"{quote}\"\n")
    };
    let stems = [
        stem("ignored.txt", "a fact"),
        stem("vendor/sdk/limits.h", "#define MAX_BATCH 50"),
        stem("kept.txt", "a fact"),
    ]
    .concat();
    let record = repo
        .read("epistem/r.md")
        .replacen("+++\n\n", &format!("{stems}+++\n\n"), 1);
    repo.write("epistem/r.md", &record);

    let run = repo.epistem(&["check"]);
    assert_eq!(run.code, 1, "{run:?}");
    let lines: Vec<&str> = run.stdout.lines().collect();
    assert_eq!(
        lines[0],
        "epistem/r.md: error: stem 1 (source): `ignored.txt` is ignored by git, so no commit can hold it [stem-field]"
    );
    assert!(
        lines[1].starts_with(
            "epistem/r.md: error: stem 2 (source): `vendor/sdk/limits.h` cannot be in a commit of this repository: git says \""
        ),
        "{run:?}"
    );
    assert_eq!(lines[2], "2 errors, 0 warnings", "{run:?}");
}

#[test]
fn reading_the_store_does_not_write_the_index() {
    let repo = store_with_r();
    repo.write("docs/guide.md", &lines(10));
    repo.write("src/a.rs", "let a = 1;\n");
    repo.git(&["add", "docs", "src"]);
    repo.ok(&["stem", "add", "r", "source", "path=src/a.rs", "lines=1"]);
    repo.commit_all("store");
    // git compares a file with the index by its timestamp first. After a change of the
    // timestamp alone, a command that then reads the file may record the new one.
    let earlier = std::time::UNIX_EPOCH + std::time::Duration::from_hours(400_000);
    for path in ["epistem/r.md", "docs/guide.md", "src/a.rs", "AGENTS.md"] {
        fs::File::options()
            .write(true)
            .open(repo.root.join(path))
            .unwrap()
            .set_modified(earlier)
            .unwrap();
    }
    let index = || fs::read(repo.root.join(".git/index")).unwrap();
    let before = index();
    for command in [
        &["check"][..],
        &["check", "--staged"],
        &["check", "--base", "HEAD"],
        &["list"],
        &["show", "r"],
    ] {
        repo.ok(command);
        assert!(index() == before, "{command:?} wrote the index");
    }
    // The files are in a state in which `git diff` writes it.
    repo.git(&["diff", "--name-only", "HEAD"]);
    assert!(index() != before);
}

#[test]
fn input_that_a_command_can_put_right_is_put_right() {
    let repo = store_with_r();
    repo.write("src/a.rs", "let a = 1;\n");
    repo.git(&["add", "src"]);
    // A path as a shell completes it.
    repo.ok(&["stem", "add", "r", "source", "path=./src/a.rs", "lines=1"]);
    // A count with a leading zero, which TOML does not take as a number.
    repo.ok(&[
        "stem",
        "add",
        "r",
        "measurement",
        "instrument=calipers",
        "method=three readings",
        "value=12.4 mm",
        "uncertainty=0.05 mm",
        "samples=03",
        "by=agent",
    ]);
    let record = repo.read("epistem/r.md");
    assert!(record.contains("path = \"src/a.rs\"\n"), "{record}");
    assert!(record.contains("samples = 3\n"), "{record}");
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
}

#[test]
fn output_that_is_not_text_is_not_recorded() {
    let repo = store_with_r();
    let before = repo.read("epistem/r.md");
    let run = repo.epistem_fed(
        &repo.root,
        &["stem", "add", "r", "command", "run=dump"],
        b"caf\xe9 au lait\n",
    );
    assert_eq!(run.code, 2, "{run:?}");
    assert_eq!(
        run.stderr,
        "epistem: standard input is not UTF-8 text, so it cannot be recorded as it was printed: pipe it through a command that prints text, such as `xxd`\n"
    );
    assert_eq!(repo.read("epistem/r.md"), before);
}

#[test]
fn a_judgment_is_dated_no_earlier_than_the_evidence() {
    let repo = Repo::new();
    repo.store();
    // Observed by a writer whose date is a day ahead of this one.
    let stem = "\n[[stem]]\nprovenance = \"command\"\nrun = \"paylane limits\"\noutput = \"50\"\nobserved = \"2026-11-15\"\nexpires = \"2026-12-15\"\n";
    repo.record("ahead", stem);
    let assessed = repo.ok(&["assess", "ahead"]);
    assert_eq!(
        assessed.stdout,
        "epistem/ahead.md: `confidence` stays `medium`, `assessed` is 2026-11-15\n"
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
}

#[test]
fn a_topic_with_whitespace_at_its_end_is_an_error() {
    let repo = store_with_r();
    let record = repo
        .read("epistem/r.md")
        .replace("topic = \"a topic\"", "topic = \"a topic \"");
    repo.write("epistem/r.md", &record);
    let run = repo.epistem(&["check"]);
    assert_eq!(run.code, 1, "{run:?}");
    assert_eq!(
        run.stdout,
        "epistem/r.md: error: `topic` starts or ends with whitespace: remove it [record-format]\n\
         1 error, 0 warnings\n"
    );
}

#[test]
fn a_file_outside_the_repository_is_not_read() {
    let repo = store_with_r();
    let outside = repo.base().join("outside.txt");
    fs::write(&outside, "a fact\n").unwrap();
    std::os::unix::fs::symlink(&outside, repo.root.join("link.txt")).unwrap();
    // No command writes such a stem, so the record is written by hand.
    let digest = "0".repeat(64);
    let stem = format!(
        "\n[[stem]]\nprovenance = \"source\"\npath = \"link.txt\"\nsha256 = \"{digest}\"\n"
    );
    let record = repo
        .read("epistem/r.md")
        .replacen("+++\n\n", &format!("{stem}+++\n\n"), 1);
    repo.write("epistem/r.md", &record);
    let run = repo.epistem(&["check"]);
    assert_eq!(run.code, 1, "{run:?}");
    assert_eq!(
        run.stdout,
        "epistem/r.md: error: stem 1 (source): `link.txt` leads outside the repository through a symbolic link [stem-field]\n\
         1 error, 0 warnings\n"
    );
}

#[test]
fn check_does_not_wait_long_for_a_command_that_holds_the_lock() {
    let repo = store_with_r();
    let lock = fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(repo.root.join(".git/epistem.lock"))
        .unwrap();
    lock.try_lock().unwrap();
    let started = std::time::Instant::now();
    let run = repo.ok(&["check"]);
    assert_eq!(run.stdout, "0 errors, 0 warnings\n");
    assert_eq!(run.stderr, "");
    assert!(started.elapsed() < std::time::Duration::from_secs(20));
}

#[test]
fn init_says_when_git_reads_its_hooks_from_another_directory() {
    let repo = Repo::new();
    repo.git(&["config", "core.hooksPath", "tools/hooks"]);
    let run = repo.ok(&["init"]);
    assert!(
        run.stdout.contains(
            "git reads its hooks from `tools/hooks` (`core.hooksPath`), where git-annex did not add its pre-commit hook: add a pre-commit hook there with the line `git annex pre-commit .`.\n"
        ),
        "{run:?}"
    );
}

#[test]
fn revise_keeps_windows_line_endings() {
    let repo = store_with_r();
    let record = repo.read("epistem/r.md").replace('\n', "\r\n");
    repo.write("epistem/r.md", &record);
    repo.ok(&[
        "revise",
        "r",
        "--claim",
        "First paragraph.\n\nSecond paragraph.",
        "--reason",
        "Low: read once.",
    ]);
    let text = repo.read("epistem/r.md");
    assert!(!has_bare_line_feed(&text), "{text:?}");
    assert!(
        text.ends_with(
            "+++\r\n\r\nFirst paragraph.\r\n\r\nSecond paragraph.\r\n\r\nLow: read once.\r\n"
        ),
        "{text:?}"
    );

    // One part alone keeps the other.
    repo.ok(&["revise", "r", "--reason", "Low: read twice."]);
    let text = repo.read("epistem/r.md");
    assert!(!has_bare_line_feed(&text), "{text:?}");
    assert!(
        text.ends_with("Second paragraph.\r\n\r\nLow: read twice.\r\n"),
        "{text:?}"
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
}

#[test]
fn whitespace_at_the_end_of_a_line_of_output_is_not_evidence() {
    let repo = store_with_r();
    let added = repo.epistem_fed(
        &repo.root,
        &["stem", "add", "r", "command", "run=x"],
        "name   size  \r\nlimits  50\t\r\n",
    );
    assert_eq!(added.code, 0, "{added:?}");
    let record = repo.read("epistem/r.md");
    assert!(
        record.contains("output = '''\nname   size\nlimits  50\n'''"),
        "{record}"
    );

    // The same lines with other line endings, and with none of the padding, are the
    // same output.
    for again in ["name   size\nlimits  50\n", "name   size \t\r\nlimits  50"] {
        let same = repo.epistem_fed(&repo.root, &["stem", "refresh", "r", "1"], again);
        assert_eq!(same.code, 0, "{same:?}");
        assert!(
            same.stdout
                .starts_with("stem 1 (command): the output is the same as recorded\n"),
            "{same:?}"
        );
    }
    assert_eq!(repo.read("epistem/r.md"), record);
}

#[test]
fn an_empty_standard_input_is_said_to_be_empty() {
    let repo = store_with_r();
    let added = repo.epistem_fed(&repo.root, &["stem", "add", "r", "command", "run=x"], "");
    assert_eq!(added.code, 2, "{added:?}");
    assert_eq!(
        added.stderr,
        "epistem: a `command` stem needs the command's output, and standard input had none: pipe it in, as in `<command> | epistem stem add ...`, or give `output=<text>`. A command that prints only on standard error needs `2>&1`. epistem does not run the command\n"
    );

    repo.ok(&["stem", "add", "r", "command", "run=x", "output=o"]);
    let before = repo.read("epistem/r.md");
    let refreshed = repo.epistem_fed(&repo.root, &["stem", "refresh", "r", "1"], "");
    assert_eq!(refreshed.code, 2, "{refreshed:?}");
    assert_eq!(
        refreshed.stderr,
        "epistem: standard input had no output to compare with the stem: run the stem's command and pipe its output in, as in `<command> | epistem stem refresh r 1`. A command that prints only on standard error needs `2>&1`. If it prints nothing now, the stem has no evidence left: correct the record. epistem does not run the command\n"
    );
    assert_eq!(repo.read("epistem/r.md"), before);
}

/// Whether `text` has a line feed that no carriage return precedes.
fn has_bare_line_feed(text: &str) -> bool {
    text.replace("\r\n", "").contains('\n')
}

#[test]
fn a_record_id_is_never_used_as_a_path() {
    let repo = store_with_r();
    let post = "+++\ntitle = \"A post\"\ndate = 2026-01-01\n+++\n\nBody.\n";
    repo.write("content/post.md", post);
    let record = repo.read("epistem/r.md");

    let cases: [&[&str]; 6] = [
        &["assess", "../content/post", "--confidence", "high"],
        &["stem", "add", "../content/post", "record", "id=r"],
        &["stem", "refresh", "../content/post"],
        // On a file system that ignores case, `R.md` would open `r.md`.
        &["assess", "R"],
        &["stem", "add", "R", "record", "id=r"],
        &["stem", "refresh", "R"],
    ];
    for arguments in cases {
        let run = repo.epistem(arguments);
        assert_eq!(run.code, 2, "{arguments:?}: {run:?}");
        assert!(
            run.stderr.contains("no record `")
                && run.stderr.contains("`epistem list` shows the records"),
            "{arguments:?}: {run:?}"
        );
    }
    assert_eq!(repo.read("content/post.md"), post);
    assert_eq!(repo.read("epistem/r.md"), record);
}

#[test]
fn stems_added_at_the_same_time_are_all_kept() {
    let repo = store_with_r();
    let children: Vec<_> = (0..8)
        .map(|number| {
            let mut command = Command::new(env!("CARGO_BIN_EXE_epistem"));
            command
                .current_dir(&repo.root)
                .args(["stem", "add", "r", "message"])
                .arg(format!("who=w{number}"))
                .arg("where=x")
                .arg(format!("quote=q{number}"))
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            repo.isolate(&mut command);
            command.spawn().unwrap()
        })
        .collect();
    for child in children {
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let record = repo.read("epistem/r.md");
    assert_eq!(record.matches("[[stem]]").count(), 8, "{record}");
    for number in 0..8 {
        assert!(record.contains(&format!("who = \"w{number}\"")), "{record}");
    }
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
}

#[test]
fn a_fence_line_inside_a_value_does_not_break_the_record() {
    let repo = store_with_r();
    let fences = |path: &str| {
        repo.read(path)
            .lines()
            .filter(|line| line.trim_end() == "+++")
            .count()
    };

    let created = repo.epistem(&[
        "new",
        "f",
        "--topic",
        "t",
        "--confidence",
        "low",
        "--recheck",
        "run\n+++\nthen",
        "--claim",
        "C.",
        "--reason",
        "x\n+++\ny",
    ]);
    assert_eq!(created.code, 0, "{created:?}");
    // The two fences, and the line of the reason, which is in the body.
    assert_eq!(fences("epistem/f.md"), 3);
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    let piped = repo.epistem_fed(
        &repo.root,
        &["stem", "add", "r", "command", "run=x"],
        "a\n+++\nb\n",
    );
    assert_eq!(piped.code, 0, "{piped:?}");
    let quoted = repo.epistem(&[
        "stem",
        "add",
        "r",
        "message",
        "who=a",
        "where=b",
        "quote=x\n+++\ny",
    ]);
    assert_eq!(quoted.code, 0, "{quoted:?}");
    let accepted = repo.epistem_fed(
        &repo.root,
        &["stem", "refresh", "r", "1", "--accept"],
        "c\n+++\nd\n",
    );
    assert_eq!(accepted.code, 0, "{accepted:?}");
    assert_eq!(fences("epistem/r.md"), 2);
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    // The values are what was given.
    let shown = repo.ok(&["show", "r"]).stdout;
    assert!(shown.contains("output = \"c\\n+++\\nd\\n\""), "{shown}");
    assert!(shown.contains("quote = \"x\\n+++\\ny\""), "{shown}");
}

#[test]
fn a_write_that_would_fail_the_check_is_refused() {
    let repo = store_with_r();
    let new = |id: &str, topic: &str, recheck: &str, claim: &str| {
        let run = repo.epistem(&[
            "new",
            id,
            "--topic",
            topic,
            "--confidence",
            "low",
            "--recheck",
            recheck,
            "--claim",
            claim,
        ]);
        assert!(
            !repo.root.join(format!("epistem/{id}.md")).exists(),
            "{id} was written"
        );
        assert_eq!(run.code, 2, "{id}: {run:?}");
        run.stderr
    };
    assert!(new("no-claim", "t", "c", "").contains("the body is empty"));
    assert!(new("no-recheck", "t", "", "C.").contains("`recheck` is empty"));
    assert!(
        new("long-topic", &"t".repeat(81), "c", "C.")
            .contains("`topic` is 81 characters, over the limit of 80")
    );
    assert!(new("long-claim", "t", "c", &"c".repeat(5000)).contains("over the limit of 4096"));

    let before = repo.read("epistem/r.md");
    let agents = repo.read("AGENTS.md");
    let token = format!("ghp_{}", "a".repeat(36));
    let piped: [(&[&str], String, &str); 2] = [
        (
            &["stem", "add", "r", "command", "run=x"],
            "o".repeat(5000),
            "over the limit of 4096",
        ),
        (
            &["stem", "add", "r", "command", "run=x"],
            format!("token {token}\n"),
            "looks like a secret",
        ),
    ];
    for (arguments, input, expected) in piped {
        let run = repo.epistem_fed(&repo.root, arguments, &input);
        assert_eq!(run.code, 2, "{expected}: {run:?}");
        assert!(run.stderr.contains(expected), "{run:?}");
        assert!(!run.stderr.contains(&token), "the secret is not echoed");
    }
    let given: [(&[&str], &str); 3] = [
        (
            &[
                "stem",
                "add",
                "r",
                "command",
                "run=x",
                "output=o",
                "observed=2030-01-01",
            ],
            "more than a day after today",
        ),
        (
            &["stem", "add", "r", "record", "id=missing"],
            "record `missing` does not exist",
        ),
        (
            &[
                "stem",
                "add",
                "r",
                "source",
                "path=AGENTS.md",
                "quote=absent text",
            ],
            "the quote is not in `AGENTS.md`",
        ),
    ];
    for (arguments, expected) in given {
        let run = repo.epistem(arguments);
        assert_eq!(run.code, 2, "{expected}: {run:?}");
        assert!(run.stderr.contains(expected), "{run:?}");
    }
    assert_eq!(repo.read("epistem/r.md"), before, "nothing was written");
    assert_eq!(repo.read("AGENTS.md"), agents);
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    // A draft is a record that is known to be unfinished.
    repo.ok(&["new", "half", "--topic", "t", "--draft"]);
    assert_eq!(repo.epistem(&["check"]).code, 1);
}

/// Writes `count` records with no stems, `filler-1` and on, and regenerates the block.
fn fillers(repo: &Repo, count: usize) {
    for number in 1..=count {
        let id = format!("filler-{number}");
        repo.write(&format!("epistem/{id}.md"), &record_text(&id, "low", ""));
    }
    repo.ok(&["index"]);
}

/// The number of lines of the epistem block in `AGENTS.md`, markers included.
fn block_lines(repo: &Repo) -> usize {
    let agents = repo.read("AGENTS.md");
    let start = agents.find("<!-- epistem:begin -->").unwrap();
    agents[start..].lines().count()
}

/// What a `budget` warning about the block says after the line counts.
const INDEX_ADVICE: &str = "delete or merge records that are no longer needed, or set a higher `index_lines` under `[budget]` in `epistem/config.toml` [budget]";

#[test]
fn a_store_has_no_record_limit_and_a_long_block_is_a_warning() {
    let repo = store_with_r();
    fillers(&repo, 40);
    // The 42nd record is written like any other.
    repo.ok(&[
        "new",
        "one-more",
        "--topic",
        "t",
        "--confidence",
        "low",
        "--recheck",
        "c",
        "--claim",
        "C.",
    ]);
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    // Past 250 lines of the block, the default, the check warns and passes.
    fillers(&repo, 240);
    let lines = block_lines(&repo);
    assert!(lines > 250, "{lines}");
    let long = repo.ok(&["check"]);
    assert_eq!(
        long.stdout,
        format!(
            "AGENTS.md: warning: the epistem block is {lines} lines, over the limit of 250: {INDEX_ADVICE}\n\
             0 errors, 1 warning\n"
        )
    );
    assert_eq!(repo.epistem(&["check", "--strict"]).code, 1);
    // A writing command is not refused over it.
    repo.ok(&[
        "new",
        "after-the-limit",
        "--topic",
        "t",
        "--confidence",
        "low",
        "--recheck",
        "c",
        "--claim",
        "C.",
    ]);
}

#[test]
fn a_committed_config_sets_the_limit_of_the_block() {
    let repo = store_with_r();
    fillers(&repo, 10);
    let lines = block_lines(&repo);

    repo.write("epistem/config.toml", "[budget]\nindex_lines = 20\n");
    let lower = repo.ok(&["check"]);
    assert_eq!(
        lower.stdout,
        format!(
            "AGENTS.md: warning: the epistem block is {lines} lines, over the limit of 20: {INDEX_ADVICE}\n\
             0 errors, 1 warning\n"
        )
    );
    repo.write(
        "epistem/config.toml",
        &format!("[budget]\nindex_lines = {lines}\n"),
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    // A staged run reads the config that the commit holds.
    repo.git(&["add", "--all"]);
    repo.write("epistem/config.toml", "[budget]\nindex_lines = 20\n");
    assert_eq!(
        repo.ok(&["check", "--staged"]).stdout,
        "0 errors, 0 warnings\n"
    );
    assert_eq!(repo.ok(&["check"]).checks(), ["budget"]);

    // A config that cannot be read stops the check, so that a typo does not pass.
    for (config, message) in [
        (
            "[budget]\nindex_line = 20\n",
            "unknown key `budget.index_line`",
        ),
        ("[budgets]\nindex_lines = 20\n", "unknown table `budgets`"),
        (
            "[budget]\nindex_lines = 0\n",
            "`budget.index_lines` must be a whole number of at least 1",
        ),
        (
            "[budget]\nindex_lines = \"20\"\n",
            "`budget.index_lines` must be a whole number of at least 1",
        ),
        ("[budget\n", "not valid TOML"),
    ] {
        repo.write("epistem/config.toml", config);
        let run = repo.epistem(&["check"]);
        assert_eq!(run.code, 2, "{config}: {run:?}");
        assert!(
            run.stderr.starts_with("epistem: epistem/config.toml: ")
                && run.stderr.contains(message),
            "{config}: {run:?}"
        );
    }
}

#[test]
fn a_source_stem_has_to_cite_a_file_that_a_commit_can_hold() {
    let repo = store_with_r();
    // A file that is not tracked yet is fine, and the writer is told to stage it.
    repo.write("notes.txt", "a fact\n");
    let added = repo.ok(&["stem", "add", "r", "source", "path=notes.txt", "lines=1"]);
    assert!(added.stdout.contains("git add notes.txt"), "{added:?}");
    repo.git(&["add", "epistem", "AGENTS.md"]);
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    let staged = repo.epistem(&["check", "--staged"]);
    assert_eq!(staged.code, 1, "{staged:?}");
    assert_eq!(
        staged.stdout,
        "epistem/r.md: error: stem 1 (source): `notes.txt` is in the work tree and not in the index: run `git add notes.txt` [source-drift]\n\
         1 error, 0 warnings\n"
    );
    repo.git(&["add", "notes.txt"]);
    assert_eq!(
        repo.ok(&["check", "--staged"]).stdout,
        "0 errors, 0 warnings\n"
    );

    // Files that no commit can hold are refused.
    repo.write(".gitignore", "ignored.txt\n");
    repo.write("ignored.txt", "a fact\n");
    let outside = repo.base().join("outside.txt");
    fs::write(&outside, "a fact\n").unwrap();
    std::os::unix::fs::symlink(&outside, repo.root.join("link.txt")).unwrap();
    let before = repo.read("epistem/r.md");
    let cases = [
        (
            ".git/config",
            "`.git/config` is inside `.git/`, which no commit holds",
        ),
        (
            "ignored.txt",
            "`ignored.txt` is ignored by git, so no commit can hold it",
        ),
        (
            "link.txt",
            "`link.txt` leads outside the repository through a symbolic link",
        ),
    ];
    for (path, reason) in cases {
        let run = repo.epistem(&[
            "stem",
            "add",
            "r",
            "source",
            &format!("path={path}"),
            "lines=1",
        ]);
        assert_eq!(run.code, 2, "{path}: {run:?}");
        assert_eq!(
            run.stderr,
            format!("epistem: the stem was not added to epistem/r.md: {reason}\n")
        );
    }
    assert_eq!(repo.read("epistem/r.md"), before);

    // Written by hand, they are errors in the check.
    let stems: String = cases
        .iter()
        .map(|(path, _)| source_stem(path, "a fact"))
        .collect();
    repo.write("epistem/by-hand.md", &record_text("by-hand", "low", &stems));
    repo.ok(&["index"]);
    let run = repo.epistem(&["check"]);
    assert_eq!(run.code, 1, "{run:?}");
    let [inside_git, ignored, outside] = cases.map(|(_, reason)| reason);
    assert_eq!(
        run.stdout,
        format!(
            "epistem/by-hand.md: error: stem 1 (source): {inside_git} [stem-field]\n\
             epistem/by-hand.md: error: stem 2 (source): {ignored} [stem-field]\n\
             epistem/by-hand.md: error: stem 3 (source): {outside} [stem-field]\n\
             3 errors, 0 warnings\n"
        )
    );
}

#[test]
fn option_values_may_start_with_a_hyphen() {
    let repo = store_with_r();
    repo.ok(&[
        "new",
        "flags",
        "--topic",
        "-j flag of make",
        "--confidence",
        "low",
        "--recheck",
        "--version prints it",
        "--claim",
        "-O2 is the default.",
        "--reason",
        "-v shows it.",
    ]);
    let record = repo.read("epistem/flags.md");
    assert!(record.contains("topic = \"-j flag of make\"\n"), "{record}");
    assert!(
        record.contains("recheck = \"--version prints it\"\n"),
        "{record}"
    );
    assert!(
        record.ends_with("\n-O2 is the default.\n\n-v shows it.\n"),
        "{record}"
    );
}

#[test]
fn a_drifted_digest_is_recorded_again_with_accept_and_not_with_lines() {
    let repo = store_with_r();
    repo.write("data.bin", "first");
    repo.ok(&["stem", "add", "r", "source", "path=data.bin", "sha256=auto"]);
    repo.commit_all("add the record");
    repo.write("data.bin", "second\n");

    let check = repo.epistem(&["check"]);
    assert_eq!(check.code, 1, "{check:?}");
    assert!(
        check.stdout.contains(
            ": record the new digest with `epistem stem refresh r 1 --accept` [source-drift]"
        ),
        "{check:?}"
    );
    assert!(!check.stdout.contains("lines="), "{check:?}");

    // Quoting lines would add a quote to a stem that holds a digest, of a file that
    // may not be text.
    let before = repo.read("epistem/r.md");
    let lines = repo.epistem(&["stem", "refresh", "r", "1", "lines=1"]);
    assert_eq!(lines.code, 2, "{lines:?}");
    assert!(lines.stderr.contains("--accept"), "{lines:?}");
    assert_eq!(repo.read("epistem/r.md"), before);
}

#[test]
fn a_file_with_windows_line_endings_keeps_them() {
    let repo = Repo::new();
    repo.store();
    let record = record_text("r", "low", &command_stem("batch: 100", "2026-12-01"));
    repo.write("epistem/r.md", &record.replace('\n', "\r\n"));
    let agents = repo.read("AGENTS.md");
    repo.write(
        "AGENTS.md",
        &format!("# Agents\n\n{agents}").replace('\n', "\r\n"),
    );
    repo.ok(&["index"]);
    assert!(!has_bare_line_feed(&repo.read("AGENTS.md")));

    repo.ok(&["assess", "r"]);
    repo.ok(&["stem", "add", "r", "command", "run=x", "output=o"]);
    let piped = repo.epistem_fed(
        &repo.root,
        &["stem", "add", "r", "command", "run=y"],
        "one\ntwo\n",
    );
    assert_eq!(piped.code, 0, "{piped:?}");
    let refreshed = repo.epistem_fed(
        &repo.root,
        &["stem", "refresh", "r", "1", "--accept"],
        "batch: 50\nwindow: 10\n",
    );
    assert_eq!(refreshed.code, 0, "{refreshed:?}");
    let text = repo.read("epistem/r.md");
    assert!(!has_bare_line_feed(&text), "{text:?}");
    assert!(text.contains("assessed = \"2026-11-14\"\r\n"), "{text:?}");
    assert_eq!(text.matches("[[stem]]\r\n").count(), 3, "{text:?}");
    // The stems changed after the judgment.
    repo.ok(&["assess", "r"]);
    assert!(!has_bare_line_feed(&repo.read("epistem/r.md")));
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
}

#[test]
fn the_staged_check_skips_intent_to_add_and_names_unmerged_paths() {
    let (repo, valid) = committed_store();
    // `git add -N` records the path and no content. The commit would not hold the file.
    repo.write("epistem/later.md", &record_text("later", "low", ""));
    repo.git(&["add", "--intent-to-add", "epistem/later.md"]);
    assert_eq!(
        repo.ok(&["check", "--staged"]).stdout,
        "0 errors, 0 warnings\n"
    );
    fs::remove_file(repo.root.join("epistem/later.md")).unwrap();
    repo.git(&["reset", "--quiet"]);

    // Two branches change the same line of the record, and the merge stops.
    repo.git(&["switch", "--quiet", "--create", "other"]);
    repo.write(
        "epistem/batch-limit.md",
        &valid.replace("The claim of batch-limit.", "One claim."),
    );
    repo.commit_all("one claim");
    repo.git(&["switch", "--quiet", "main"]);
    repo.write(
        "epistem/batch-limit.md",
        &valid.replace("The claim of batch-limit.", "Another claim."),
    );
    repo.commit_all("another claim");
    let mut merge = Command::new("git");
    merge
        .arg("-C")
        .arg(&repo.root)
        .args(["merge", "--quiet", "other"]);
    repo.isolate(&mut merge);
    assert!(!merge.output().unwrap().status.success(), "the merge stops");

    let run = repo.epistem(&["check", "--staged"]);
    assert_eq!(run.code, 2, "{run:?}");
    assert_eq!(
        run.stderr,
        "epistem: the merge is not resolved for epistem/batch-limit.md: resolve it and stage the result, then run the check again\n"
    );
}

#[test]
fn an_artifact_needs_a_record_and_is_reported_until_a_stem_cites_it() {
    let repo = annexed_store_with_r();
    let source = repo.base().join("capture.bin");
    fs::write(&source, b"capture bytes").unwrap();
    let source = source.to_str().unwrap();

    let ghost = repo.epistem(&["artifact", "add", source, "--record", "ghost"]);
    assert_eq!(ghost.code, 2, "{ghost:?}");
    assert!(ghost.stderr.contains("no record `ghost`"), "{ghost:?}");
    assert!(!repo.root.join("epistem/.artifacts/ghost").exists());

    // Added and not yet cited is a state on the way, so it is a warning.
    repo.ok(&["artifact", "add", source, "--record", "r"]);
    let uncited = repo.ok(&["check"]);
    assert_eq!(
        uncited.stdout,
        "epistem/.artifacts/r/capture.bin: warning: no stem cites it: write it into one with `epistem artifact add epistem/.artifacts/r/capture.bin --stem <n>` [artifact-uncited]\n\
         0 errors, 1 warning\n"
    );
    repo.ok(&[
        "stem",
        "add",
        "r",
        "measurement",
        "instrument=i",
        "method=m",
        "value=v",
        "uncertainty=u",
        "samples=1",
        "by=agent",
    ]);
    repo.ok(&["artifact", "add", source, "--record", "r", "--stem", "1"]);
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
}

#[test]
fn messages_name_the_actual_problem() {
    let repo = annexed_store_with_r();
    let empty_name = repo.epistem(&["stem", "add", "r", "command", "=x", "output=o"]);
    assert_eq!(empty_name.code, 2, "{empty_name:?}");
    assert!(
        empty_name.stderr.contains("`=x` has no field name"),
        "{empty_name:?}"
    );
    let provenance = repo.epistem(&[
        "stem",
        "add",
        "r",
        "command",
        "run=t",
        "output=o",
        "provenance=source",
    ]);
    assert_eq!(provenance.code, 2, "{provenance:?}");
    assert!(
        provenance.stderr.contains("`provenance` is not a field"),
        "{provenance:?}"
    );

    // The store is in the work tree and nothing of it is staged.
    let nothing_staged = repo.ok(&["check", "--staged"]);
    assert_eq!(
        nothing_staged.stdout,
        "the index holds no store files, so no record is part of the commit: run `git add epistem AGENTS.md`\n"
    );

    // An annexed file that was unlocked is locked again, not added again.
    let source = repo.base().join("capture.bin");
    fs::write(&source, b"capture bytes").unwrap();
    repo.ok(&["artifact", "add", source.to_str().unwrap(), "--record", "r"]);
    repo.git(&[
        "annex",
        "unlock",
        "--quiet",
        "epistem/.artifacts/r/capture.bin",
    ]);
    repo.git(&["add", "epistem/.artifacts/r/capture.bin"]);
    let unlocked = repo.epistem(&["check"]);
    assert_eq!(unlocked.code, 1, "{unlocked:?}");
    assert!(
        unlocked.stdout.contains(
            "epistem/.artifacts/r/capture.bin: error: an unlocked annexed file: lock it with `git annex lock epistem/.artifacts/r/capture.bin` [artifact-blob]"
        ),
        "{unlocked:?}"
    );
}

#[test]
fn an_error_that_is_already_in_the_store_does_not_block_another_write() {
    let repo = store_with_r();
    // A record file that is not text, and one with a field left empty.
    fs::write(
        repo.root.join("epistem/not-text.md"),
        b"+++\nid = \"\xff\"\n",
    )
    .unwrap();
    repo.ok(&["new", "half", "--topic", "t", "--draft"]);
    let errors = "epistem/half.md: error: `confidence` is empty [record-format]\n\
                  epistem/half.md: error: `recheck` is empty [record-format]\n\
                  epistem/half.md: error: the body is empty: its first paragraph states the claim [record-format]\n\
                  epistem/not-text.md: error: the file is not valid UTF-8 [record-format]\n\
                  4 errors, 0 warnings\n";
    assert_eq!(repo.epistem(&["check"]).stdout, errors);

    // Neither is the business of a write to another record.
    assert_eq!(
        repo.ok(&["stem", "add", "r", "command", "run=x", "output=o"])
            .stdout,
        "added stem 1 (command) to epistem/r.md\n"
    );
    let stem = "\n[[stem]]\nprovenance = \"command\"\nrun = \"x\"\noutput = \"o\"\nobserved = \"2026-11-14\"\nexpires = \"2026-12-14\"\n+++\n";
    let record = repo.read("epistem/r.md");
    assert!(record.ends_with(&format!("{stem}\nC.\n")), "{record}");
    // The block cannot be written while a record cannot be read, and the record is
    // created all the same.
    let created = repo.ok(&[
        "new",
        "another",
        "--topic",
        "t",
        "--confidence",
        "low",
        "--recheck",
        "c",
        "--claim",
        "C.",
    ]);
    assert_eq!(
        created.stdout,
        "created epistem/another.md\n\
         AGENTS.md was not updated (epistem/not-text.md: the file is not valid UTF-8): run `epistem index` once that is fixed\n\
         Add evidence with `epistem stem add another <provenance> name=value...`.\n"
    );
    assert_eq!(
        repo.read("epistem/another.md"),
        "+++\nid = \"another\"\ntopic = \"t\"\nconfidence = \"low\"\nrecheck = \"c\"\n+++\n\nC.\n"
    );
    let refreshed = repo.epistem_fed(
        &repo.root,
        &["stem", "refresh", "r", "1", "--accept"],
        "p\n",
    );
    assert_eq!(refreshed.code, 0, "{refreshed:?}");
    let record = repo.read("epistem/r.md");
    assert!(
        record.contains("run = \"x\"\noutput = \'\'\'\np\n\'\'\'\n"),
        "{record}"
    );
    // A stem added to the unfinished record is not refused for what the record lacks.
    assert_eq!(
        repo.ok(&["stem", "add", "half", "command", "run=x", "output=o"])
            .stdout,
        "added stem 1 (command) to epistem/half.md\n"
    );
    let record = repo.read("epistem/half.md");
    assert!(record.ends_with(stem), "{record}");
    // The writes put nothing right and nothing wrong.
    assert_eq!(repo.epistem(&["check"]).stdout, errors);
}

/// A `git-annex` that reports `version`, and for `add` exits with success having printed
/// and annexed nothing, as git-annex does for a file name it cannot decode.
fn silent_annex(repo: &Repo) -> PathBuf {
    let bin = repo.base().join("silent-bin");
    fs::create_dir(&bin).unwrap();
    let script = bin.join("git-annex");
    fs::write(
        &script,
        "#!/bin/sh\ncase \"$1\" in\n  version) echo 10.20261113; exit 0 ;;\n  add) exit 0 ;;\n  *) exit 1 ;;\nesac\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

#[test]
fn a_git_annex_run_that_adds_nothing_is_a_failure_with_its_own_message() {
    let mut repo = annexed_store_with_r();
    repo.git(&["config", "annex.dotfiles", "true"]);
    let source = repo.base().join("capture.bin");
    fs::write(&source, b"capture bytes").unwrap();
    let bin = silent_annex(&repo);
    repo.path = Some(format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap()
    ));

    let run = repo.epistem(&["artifact", "add", source.to_str().unwrap(), "--record", "r"]);
    assert_eq!(run.code, 2, "{run:?}");
    assert!(
        run.stderr
            .contains("git-annex reported no file and annexed nothing"),
        "{run:?}"
    );
    assert!(!run.stderr.contains("is not an annexed file"), "{run:?}");
    assert!(
        fs::symlink_metadata(repo.root.join("epistem/.artifacts/r/capture.bin")).is_err(),
        "the copy is removed"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn an_artifact_with_a_name_that_is_not_ascii_is_added_in_any_locale() {
    let repo = annexed_store_with_r();
    let source = repo.base().join("na\u{ef}ve.png");
    fs::write(&source, b"image bytes").unwrap();
    for locale in ["C", "POSIX", "en_US.UTF-8"] {
        let added = repo.epistem_with(
            &["artifact", "add", source.to_str().unwrap(), "--record", "r"],
            &[("LC_ALL", locale)],
        );
        assert_eq!(added.code, 0, "{locale}: {added:?}");
        let fetched = repo.epistem_with(
            &["artifact", "get", ".artifacts/r/na\u{ef}ve.png"],
            &[("LC_ALL", locale)],
        );
        assert_eq!(fetched.code, 0, "{locale}: {fetched:?}");
    }
}

#[test]
fn a_cited_path_in_the_wrong_letter_case_is_refused_with_the_real_name() {
    // On a file system that ignores letter case the misspelled path opens the file, and
    // on one that does not it names no file. The answer is the same on both.
    let repo = store_with_r();
    repo.write("docs/Notes.txt", "a fact\n");
    repo.commit_all("add the notes");
    let before = repo.read("epistem/r.md");
    let real_name = "`docs/notes.txt` is spelled `docs/Notes.txt` in the repository";

    let added = repo.epistem(&[
        "stem",
        "add",
        "r",
        "source",
        "path=docs/notes.txt",
        "lines=1",
    ]);
    assert_eq!(added.code, 2, "{added:?}");
    assert!(added.stderr.contains(real_name), "{added:?}");
    assert_eq!(repo.read("epistem/r.md"), before);

    // Written by hand, it is an error in the work tree and in the index, and refresh
    // does not read the file under the wrong name.
    repo.record("by-hand", &source_stem("docs/notes.txt", "a fact"));
    let expected = format!(
        "epistem/by-hand.md: error: stem 1 (source): {real_name}: cite it under that name [stem-field]\n1 error, 0 warnings\n"
    );
    assert_eq!(repo.epistem(&["check"]).stdout, expected);
    repo.git(&["add", "--all"]);
    assert_eq!(repo.epistem(&["check", "--staged"]).stdout, expected);
    let refreshed = repo.epistem(&["stem", "refresh", "by-hand"]);
    assert_eq!(refreshed.code, 2, "{refreshed:?}");
    assert!(refreshed.stderr.contains(real_name), "{refreshed:?}");
}

#[test]
fn a_repository_that_git_refuses_is_reported_with_the_reason_git_gives() {
    let (repo, _) = committed_store();
    // git treats the repository as owned by another user, as it does for root on a
    // checkout that a user owns.
    let refused = [("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1")];
    for arguments in [&["list"][..], &["check"], &["show", "batch-limit"]] {
        let run = repo.epistem_with(arguments, &refused);
        assert_eq!(run.code, 2, "{arguments:?}: {run:?}");
        assert!(
            run.stderr.contains("dubious ownership"),
            "{arguments:?}: {run:?}"
        );
        assert!(
            !run.stderr.contains("is not inside a git work tree"),
            "{arguments:?}: {run:?}"
        );
    }
    // The hook reports a check that could not run. Staying silent would read as a pass.
    let hook = repo.epistem_with(&["check", "--agent-hook"], &refused);
    assert_eq!(hook.code, 2, "{hook:?}");
    assert!(hook.stderr.contains("dubious ownership"), "{hook:?}");

    // A directory that is in no repository is still that.
    let outside = repo.epistem_in(&repo.base(), &["list"]);
    assert_eq!(outside.code, 2, "{outside:?}");
    assert!(
        outside.stderr.contains("is not inside a git work tree"),
        "{outside:?}"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn a_record_file_whose_name_is_not_utf8_is_a_finding_in_both_modes() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let (repo, _) = committed_store();
    let name = OsStr::from_bytes(b"bad\xff.md");
    fs::write(
        repo.root.join("epistem").join(name),
        record_text("bad", "low", ""),
    )
    .unwrap();
    let finding = "error: the file name is not valid UTF-8: rename the file [record-format]";

    let work_tree = repo.epistem(&["check"]);
    assert_eq!(work_tree.code, 1, "{work_tree:?}");
    assert!(work_tree.stdout.contains(finding), "{work_tree:?}");
    repo.git(&["add", "--all"]);
    let staged = repo.epistem(&["check", "--staged"]);
    assert_eq!(staged.code, 1, "{staged:?}");
    assert!(staged.stdout.contains(finding), "{staged:?}");
}

#[test]
fn a_writer_says_that_it_waits_for_the_lock_and_gives_up_after_the_limit() {
    let repo = annexed_store_with_r();
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(repo.root.join(".git/epistem.lock"))
        .unwrap();
    lock.lock().unwrap();
    let limit = [("EPISTEM_LOCK_TIMEOUT", "3")];

    // Commands that only read do not take the lock.
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    repo.ok(&["list"]);
    repo.ok(&["show", "r"]);

    let started = Instant::now();
    let waited = repo.epistem_with(&["assess", "r"], &limit);
    assert_eq!(waited.code, 2, "{waited:?}");
    assert!(started.elapsed() >= Duration::from_secs(3), "{waited:?}");
    assert_eq!(
        waited.stderr,
        "epistem: waiting for another epistem command to finish: it holds the lock .git/epistem.lock\n\
         epistem: the lock .git/epistem.lock was still held after 3 seconds: if no other epistem command is running, run the command again\n"
    );
    assert!(!repo.read("epistem/r.md").contains("assessed"));

    // An artifact is annexed without the lock, which is taken only to write a stem.
    let source = repo.base().join("capture.bin");
    fs::write(&source, b"capture bytes").unwrap();
    let added = repo.epistem_with(
        &["artifact", "add", source.to_str().unwrap(), "--record", "r"],
        &limit,
    );
    assert_eq!(added.code, 0, "{added:?}");
    assert_eq!(added.stderr, "");

    drop(lock);
    repo.ok(&["assess", "r"]);
}

#[test]
fn a_file_that_was_made_read_only_is_not_replaced() {
    let repo = store_with_r();
    let read_only = |path: &str| {
        fs::set_permissions(repo.root.join(path), fs::Permissions::from_mode(0o444)).unwrap();
    };
    read_only("epistem/r.md");
    let before = repo.read("epistem/r.md");
    for arguments in [
        &["stem", "add", "r", "command", "run=x", "output=o"][..],
        &["assess", "r"],
    ] {
        let run = repo.epistem(arguments);
        assert_eq!(run.code, 2, "{arguments:?}: {run:?}");
        assert!(
            run.stderr.contains("cannot write") && run.stderr.contains("epistem/r.md"),
            "{arguments:?}: {run:?}"
        );
    }
    assert_eq!(repo.read("epistem/r.md"), before);

    read_only("AGENTS.md");
    let agents = repo.read("AGENTS.md");
    let new = repo.epistem(&[
        "new",
        "other",
        "--topic",
        "t",
        "--confidence",
        "low",
        "--recheck",
        "c",
        "--claim",
        "C.",
    ]);
    assert_eq!(new.code, 2, "{new:?}");
    assert!(
        new.stderr.contains("cannot write") && new.stderr.contains("AGENTS.md"),
        "{new:?}"
    );
    assert_eq!(repo.read("AGENTS.md"), agents);
    assert!(
        !repo.root.join("epistem/other.md").exists(),
        "a record that the block cannot list is not created"
    );
    let index = repo.epistem(&["index"]);
    assert_eq!(index.code, 0, "the block is current, so nothing is written");
}

#[test]
fn a_leftover_temporary_file_is_reported() {
    let (repo, _) = committed_store();
    repo.write("epistem/.epistem-abc123.tmp", "half a record\n");
    repo.write(".epistem-def456.tmp", "half a block\n");

    let work_tree = repo.ok(&["check"]);
    assert_eq!(
        work_tree.stdout,
        ".epistem-def456.tmp: warning: a temporary file that an epistem command left behind: delete it [temporary-file]\n\
         epistem/.epistem-abc123.tmp: warning: a temporary file that an epistem command left behind: delete it [temporary-file]\n\
         0 errors, 2 warnings\n"
    );
    // Staged, they would be part of the commit.
    repo.git(&["add", "--all"]);
    let staged = repo.epistem(&["check", "--staged"]);
    assert_eq!(staged.code, 1, "{staged:?}");
    assert_eq!(
        staged.stdout,
        ".epistem-def456.tmp: error: a temporary file that an epistem command left behind is staged: take it out with `git rm --cached .epistem-def456.tmp` and delete it [temporary-file]\n\
         epistem/.epistem-abc123.tmp: error: a temporary file that an epistem command left behind is staged: take it out with `git rm --cached epistem/.epistem-abc123.tmp` and delete it [temporary-file]\n\
         2 errors, 0 warnings\n"
    );
}

#[test]
fn a_staged_block_that_differs_says_which_file_to_stage() {
    let (repo, _) = committed_store();
    repo.ok(&[
        "new",
        "later",
        "--topic",
        "found later",
        "--confidence",
        "low",
        "--recheck",
        "c",
        "--claim",
        "C.",
    ]);
    let not_staged = "AGENTS.md: error: the staged block lists `later`, and `epistem/later.md` is not staged: run `git add epistem/later.md` [index-block]\n\
                      1 error, 0 warnings\n";

    // The block is staged and the record it lists is not: `epistem index` would write
    // the same block again.
    repo.git(&["add", "AGENTS.md"]);
    assert_eq!(repo.epistem(&["check", "--staged"]).stdout, not_staged);
    repo.git(&["add", "--intent-to-add", "epistem/later.md"]);
    assert_eq!(repo.epistem(&["check", "--staged"]).stdout, not_staged);

    // The other way round: the record is staged and the block that lists it is not.
    repo.git(&["add", "epistem/later.md"]);
    repo.git(&["restore", "--staged", "AGENTS.md"]);
    assert_eq!(
        repo.epistem(&["check", "--staged"]).stdout,
        "AGENTS.md: error: the staged block does not match the staged records, and the block in the work tree does: run `git add AGENTS.md` [index-block]\n\
         1 error, 0 warnings\n"
    );
    repo.git(&["add", "AGENTS.md"]);
    assert_eq!(
        repo.ok(&["check", "--staged"]).stdout,
        "0 errors, 0 warnings\n"
    );

    // A block that was never staged: `epistem index` finds the one in the work tree
    // current and writes nothing.
    repo.git(&["rm", "--quiet", "--cached", "AGENTS.md"]);
    assert_eq!(
        repo.epistem(&["check", "--staged"]).stdout,
        "AGENTS.md: error: the index has no epistem block in `AGENTS.md`, and the block in the work tree matches the staged records: run `git add AGENTS.md` [index-block]\n\
         1 error, 0 warnings\n"
    );
}

/// The front matter of a record file, without the body.
fn front_matter(record: &str) -> &str {
    record.rsplit_once("+++\n").unwrap().0
}

#[test]
fn a_source_stem_with_a_commit_quotes_what_the_commit_holds() {
    let repo = store_with_r();
    repo.write("src/limits.py", "MAX_BATCH = 50\nWINDOW = 10\n");
    repo.git(&["add", "src/limits.py"]);
    repo.git(&[
        "commit",
        "--quiet",
        "--message",
        "Set the batch limit\n\nThe upstream API rejects more than 50 jobs.\nSeen on the staging queue.",
    ]);
    let commit = repo.git(&["rev-parse", "HEAD"]).trim().to_owned();
    let short = &commit[..10];
    // The file changes after the commit, and is not even staged.
    repo.write("src/limits.py", "MAX_BATCH = 80\n");

    // Any name for the commit is taken, and the full id is what the record holds.
    let added = repo.ok(&[
        "stem",
        "add",
        "r",
        "source",
        "rev=HEAD",
        "path=src/limits.py",
        "lines=1",
    ]);
    assert_eq!(added.stdout, "added stem 1 (source) to epistem/r.md\n");
    let record = repo.read("epistem/r.md");
    assert!(
        front_matter(&record).ends_with(&format!(
            "\n[[stem]]\nprovenance = \"source\"\npath = \"src/limits.py\"\nrev = \"{commit}\"\nquote = \"MAX_BATCH = 50\"\n"
        )),
        "{record}"
    );

    // Without a path, the lines are those of the commit's message.
    let added = repo.ok(&[
        "stem",
        "add",
        "r",
        "source",
        &format!("rev={short}"),
        "lines=3-4",
    ]);
    assert_eq!(added.stdout, "added stem 2 (source) to epistem/r.md\n");
    let record = repo.read("epistem/r.md");
    assert!(
        front_matter(&record).ends_with(&format!(
            "\n[[stem]]\nprovenance = \"source\"\nrev = \"{commit}\"\nquote = '''\nThe upstream API rejects more than 50 jobs.\nSeen on the staging queue.\n'''\n"
        )),
        "{record}"
    );

    // Neither stem has a date, and neither depends on the file as it is now.
    assert!(!record.contains("expires"), "{record}");
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    repo.git(&["add", "epistem", "AGENTS.md"]);
    assert_eq!(
        repo.ok(&["check", "--staged"]).stdout,
        "0 errors, 0 warnings\n"
    );
    assert_eq!(repo.ok(&["list"]).stdout, "r  [supported]  low  a topic\n");
    let rechecked = repo.ok(&["stem", "refresh", "r", "1"]);
    assert_eq!(
        rechecked.stdout,
        format!("stem 1 (source): `src/limits.py` at commit {short} still matches\n")
    );

    let cases: [(&[&str], String); 4] = [
        (
            &["rev=no-such-branch", "path=src/limits.py", "lines=1"],
            "`rev=no-such-branch` does not name a commit in this repository".to_owned(),
        ),
        (
            &["rev=HEAD", "path=src/absent.py", "lines=1"],
            format!("`src/absent.py` is not a file in commit {short}"),
        ),
        (
            &["rev=HEAD", "path=src/limits.py", "quote=MAX_BATCH = 80"],
            format!(
                "stem 3 (source): the quote is not in `src/limits.py` at commit {short} [source-drift]"
            ),
        ),
        (
            &["rev=HEAD", "sha256=auto"],
            "`sha256=auto` needs `path=<file>`".to_owned(),
        ),
    ];
    for (fields, expected) in cases {
        let run = repo.epistem(&[&["stem", "add", "r", "source"], fields].concat());
        assert_eq!(run.code, 2, "{fields:?}: {run:?}");
        assert!(run.stderr.contains(&expected), "{fields:?}: {run:?}");
    }
    assert_eq!(repo.read("epistem/r.md"), record);
}

#[test]
fn a_commit_is_cited_by_its_full_id_and_one_the_clone_lacks_is_a_warning() {
    let repo = store_with_r();
    repo.commit_all("store");
    let pinned = |rev: &str| {
        format!("\n[[stem]]\nprovenance = \"source\"\nrev = \"{rev}\"\nquote = \"store\"\n")
    };

    // A name that can come to mean another commit is not a commit id.
    repo.record("moving", &pinned("HEAD"));
    let moving = repo.epistem(&["check"]);
    assert_eq!(moving.code, 1, "{moving:?}");
    assert_eq!(
        moving.stdout,
        "epistem/moving.md: error: stem 1 (source): `rev` must be a full commit id of 40 hexadecimal characters: `epistem stem add` writes it from any revision [stem-field]\n\
         1 error, 0 warnings\n"
    );
    fs::remove_file(repo.root.join("epistem/moving.md")).unwrap();

    // A shallow clone, or a commit that was never pushed: nothing can be compared.
    let unknown = "0123456789abcdef0123456789abcdef01234567";
    repo.record("elsewhere", &pinned(unknown));
    let lacking = repo.ok(&["check"]);
    assert_eq!(
        lacking.stdout,
        "epistem/elsewhere.md: warning: stem 1 (source): commit 0123456789 is not in this clone, so the stem cannot be compared with it: fetch the commit, or cite one that the repository keeps [commit-missing]\n\
         0 errors, 1 warning\n"
    );
    assert_eq!(repo.epistem(&["check", "--strict"]).code, 1);
    assert_eq!(
        repo.ok(&["list", "--state", "needs-recheck"])
            .stdout
            .lines()
            .next(),
        Some("elsewhere  [needs-recheck]  medium  topic of elsewhere")
    );
}

#[test]
fn a_source_stem_can_say_that_a_text_is_absent_from_its_file() {
    let repo = store_with_r();
    repo.write(
        "src/app.py",
        "import json\n\ndef load(path):\n    return json.load(open(path))\n",
    );
    repo.git(&["add", "src/app.py"]);

    let added = repo.ok(&[
        "stem",
        "add",
        "r",
        "source",
        "path=src/app.py",
        "absent=import yaml",
    ]);
    assert_eq!(added.stdout, "added stem 1 (source) to epistem/r.md\n");
    let record = repo.read("epistem/r.md");
    assert!(
        front_matter(&record).ends_with(
            "\n[[stem]]\nprovenance = \"source\"\npath = \"src/app.py\"\nabsent = \"import yaml\"\n"
        ),
        "{record}"
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    // Lines that move do not matter, which they do to the output of `grep -n`.
    repo.write(
        "src/app.py",
        "# Loads the configuration.\nimport json\n\n\ndef load(path):\n    return json.load(open(path))\n",
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    assert_eq!(
        repo.ok(&["stem", "refresh", "r"]).stdout,
        "stem 1 (source): `src/app.py` still matches\n"
    );

    repo.write("src/app.py", "import json\nimport yaml\n");
    let appeared = repo.epistem(&["check"]);
    assert_eq!(appeared.code, 1, "{appeared:?}");
    assert_eq!(
        appeared.stdout,
        "epistem/r.md: error: stem 1 (source): the `absent` text is in `src/app.py`: read the claim again and correct the record [source-drift]\n\
         1 error, 0 warnings\n"
    );
    assert_eq!(
        repo.ok(&["list"]).stdout,
        "r  [needs-recheck]  low  a topic\n"
    );
    // No command can record that away.
    let refreshed = repo.epistem(&["stem", "refresh", "r", "--accept"]);
    assert_eq!(refreshed.code, 1, "{refreshed:?}");
    assert_eq!(
        refreshed.stdout,
        "stem 1 (source): the `absent` text is in `src/app.py`\n\
         Nothing was changed. The claim rests on the text being absent: read it again and correct the record.\n"
    );
    let quoted = repo.epistem(&["stem", "refresh", "r", "lines=1"]);
    assert_eq!(quoted.code, 2, "{quoted:?}");
    assert!(quoted.stderr.contains("holds no quote"), "{quoted:?}");
    assert_eq!(repo.read("epistem/r.md"), record);

    // A stem that is false when it is written is not written.
    let present = repo.epistem(&[
        "stem",
        "add",
        "r",
        "source",
        "path=src/app.py",
        "absent=import json",
    ]);
    assert_eq!(present.code, 2, "{present:?}");
    assert!(
        present
            .stderr
            .contains("stem 2 (source): the `absent` text is in `src/app.py` [source-drift]"),
        "{present:?}"
    );
}

#[test]
fn a_document_stem_holds_a_reading_where_a_figure_has_nothing_to_quote() {
    let repo = store_with_r();
    let added = repo.ok(&[
        "stem",
        "add",
        "r",
        "document",
        "title=Rev B schematic",
        "revision=B2",
        "locator=sheet 3, U4",
        "reading=EN (pin 4) is tied to VBAT through R12.",
    ]);
    assert_eq!(added.stdout, "added stem 1 (document) to epistem/r.md\n");
    let record = repo.read("epistem/r.md");
    assert!(
        front_matter(&record).ends_with(
            "locator = \"sheet 3, U4\"\nreading = \"EN (pin 4) is tied to VBAT through R12.\"\nobserved = \"2026-11-14\"\n"
        ),
        "{record}"
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    let neither = repo.epistem(&[
        "stem",
        "add",
        "r",
        "document",
        "title=Rev B schematic",
        "revision=B2",
        "locator=sheet 3, U4",
    ]);
    assert_eq!(neither.code, 2, "{neither:?}");
    assert!(
        neither.stderr.contains(
            "stem 2 (document): missing `quote`, or `reading` for what was read from a figure [stem-field]"
        ),
        "{neither:?}"
    );
}

#[test]
fn stem_add_asks_for_a_judgment_only_where_the_check_would() {
    // A record that no commit holds: its confidence was given with it, and the check
    // compares nothing.
    let repo = store_with_r();
    for (number, output) in [(1, "one"), (2, "two")] {
        let added = repo.ok(&[
            "stem",
            "add",
            "r",
            "command",
            "run=x",
            &format!("output={output}"),
        ]);
        assert_eq!(
            added.stdout,
            format!("added stem {number} (command) to epistem/r.md\n")
        );
    }
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    // Once a commit holds the record, new evidence is a change that the check reports.
    repo.ok(&[
        "new",
        "guess",
        "--topic",
        "a guess",
        "--confidence",
        "low",
        "--recheck",
        "c",
        "--claim",
        "C.",
    ]);
    repo.commit_all("store");
    for (id, number) in [("r", 3), ("guess", 1)] {
        let added = repo.ok(&["stem", "add", id, "command", "run=x", "output=more"]);
        assert_eq!(
            added.stdout,
            format!(
                "added stem {number} (command) to epistem/{id}.md\n{}",
                judge_again(id)
            )
        );
    }
    let unjudged = repo.epistem(&["check"]);
    assert_eq!(unjudged.code, 1, "{unjudged:?}");
    assert_eq!(
        unjudged.checks(),
        ["confidence-unchanged", "confidence-unchanged"]
    );
}

#[test]
fn the_help_of_stem_add_says_what_goes_in_a_script() {
    let repo = Repo::new();
    let help = repo.ok(&["stem", "add", "--help"]).stdout;
    let help = help.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        help.contains(
            "One command line can be as long as it has to be. A procedure of several commands goes in a committed script"
        ),
        "{help}"
    );
    assert!(!help.contains("too long for one line"), "{help}");
}

#[test]
fn new_wraps_the_claim_and_the_reason() {
    let repo = Repo::new();
    repo.store();
    let claim = "The upload worker retries a failed part three times with a delay that doubles from one second, and it gives up on the whole upload when one part has failed four times in a row.";
    let reason = "Medium: read from the retry loop in the worker and from one log of a failed upload, where the fourth failure of part 7 ended the job. No test covers the limit.";
    repo.ok(&[
        "new",
        "retry-limit",
        "--topic",
        "how often an upload part is retried",
        "--confidence",
        "medium",
        "--recheck",
        "Read the retry loop.",
        "--claim",
        claim,
        "--reason",
        reason,
    ]);
    let record = repo.read("epistem/retry-limit.md");
    let body = record.rsplit_once("+++\n").unwrap().1;
    for line in body.lines() {
        assert!(line.chars().count() <= 88, "{line}");
    }
    // The words are the ones given, in two paragraphs.
    let paragraphs: Vec<String> = body
        .trim()
        .split("\n\n")
        .map(|paragraph| paragraph.replace('\n', " "))
        .collect();
    assert_eq!(paragraphs, [claim, reason]);
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
}

/// A text of `count` lines.
fn lines(count: usize) -> String {
    let lines: Vec<String> = (1..=count).map(|n| format!("line {n}")).collect();
    lines.join("\n") + "\n"
}

/// What a `doc-size` finding says to do, after the line counts.
const DOC_ADVICE: &str = "cut repetition, rationale, and history, and move findings to records. If it is one procedure or reference that has to be read whole, add the line `<!-- epistem:ignore doc-size: <reason> -->` to it. Do not split it into parts that are read in sequence [doc-size]";

#[test]
fn a_doc_over_its_line_limit_is_an_error_when_it_is_new_or_grew() {
    let repo = store_with_r();
    repo.commit_all("store");
    repo.write("docs/guide.md", &lines(250));
    repo.write("docs/long.md", &lines(260));
    repo.write("README.md", &lines(100));
    repo.write("tools/README.md", &lines(101));
    // Not the docs that the limits are for: instructions to agents, a dot directory,
    // and a file that is not Markdown. The store has limits of its own.
    repo.write("CLAUDE.md", &lines(400));
    repo.write(".github/notes.md", &lines(400));
    repo.write("docs/data.txt", &lines(400));
    let agents = repo.read("AGENTS.md");
    repo.write("AGENTS.md", &format!("{agents}\n{}", lines(400)));
    repo.git(&["add", "--all"]);
    // A file that git does not track is not checked.
    repo.write("docs/scratch.md", &lines(400));

    let new = "docs/long.md: error: a new file of 260 lines, over the limit of 250 for a doc: ADVICE\n\
               tools/README.md: error: a new file of 101 lines, over the limit of 100 for a README: ADVICE\n\
               2 errors, 0 warnings\n"
        .replace("ADVICE", DOC_ADVICE);
    for mode in [&["check"][..], &["check", "--staged"]] {
        let run = repo.epistem(mode);
        assert_eq!(run.code, 1, "{mode:?}: {run:?}");
        assert_eq!(run.stdout, new, "{mode:?}");
    }

    // Once a commit holds them, they are over the limit and did not grow.
    repo.git(&["commit", "--quiet", "--message", "docs"]);
    let old = "docs/long.md: warning: 260 lines, over the limit of 250 for a doc. It did not grow since HEAD, and adding to it is an error: ADVICE\n\
               tools/README.md: warning: 101 lines, over the limit of 100 for a README. It did not grow since HEAD, and adding to it is an error: ADVICE\n\
               0 errors, 2 warnings\n"
        .replace("ADVICE", DOC_ADVICE);
    assert_eq!(repo.ok(&["check"]).stdout, old);

    repo.write("docs/long.md", &lines(261));
    let grown = repo.epistem(&["check"]);
    assert_eq!(grown.code, 1, "{grown:?}");
    let grew = "docs/long.md: error: 261 lines, over the limit of 250 for a doc, up from 260 at HEAD: ADVICE\n"
        .replace("ADVICE", DOC_ADVICE);
    assert!(grown.stdout.starts_with(&grew), "{grown:?}");
    // The commit records the index, where the file has not grown yet.
    assert_eq!(repo.ok(&["check", "--staged"]).stdout, old);
    repo.git(&["add", "docs/long.md"]);
    let staged = repo.epistem(&["check", "--staged"]);
    assert_eq!(staged.code, 1, "{staged:?}");
    assert!(staged.stdout.starts_with(&grew), "{staged:?}");

    // Against a base that does not have the file, it is new.
    let first = repo.git(&["rev-list", "--max-parents=0", "HEAD"]);
    let since_first = repo.epistem(&["check", "--base", first.trim()]);
    assert!(
        since_first
            .stdout
            .starts_with("docs/long.md: error: a new file of 261 lines, "),
        "{since_first:?}"
    );

    repo.write("docs/long.md", &lines(250));
    let cut = repo.ok(&["check"]);
    assert_eq!(cut.checks(), ["doc-size"], "{cut:?}");
    assert!(
        cut.stdout.starts_with("tools/README.md: warning: "),
        "{cut:?}"
    );
}

#[test]
fn a_doc_that_was_moved_is_compared_with_the_file_it_was() {
    let repo = store_with_r();
    repo.write("docs/long.md", &lines(260));
    repo.commit_all("docs");
    repo.git(&["mv", "docs/long.md", "docs/reference.md"]);
    let moved = "docs/reference.md: warning: 260 lines, over the limit of 250 for a doc. It did not grow since HEAD, where it was `docs/long.md`, and adding to it is an error: ADVICE\n\
                 0 errors, 1 warning\n"
        .replace("ADVICE", DOC_ADVICE);
    for mode in [&["check"][..], &["check", "--staged"]] {
        assert_eq!(repo.ok(mode).stdout, moved, "{mode:?}");
    }

    repo.write("docs/reference.md", &lines(262));
    let grown = repo.epistem(&["check"]);
    assert_eq!(grown.code, 1, "{grown:?}");
    let grew = "docs/reference.md: error: 262 lines, over the limit of 250 for a doc, up from 260 as `docs/long.md` at HEAD: ADVICE\n\
                1 error, 0 warnings\n"
        .replace("ADVICE", DOC_ADVICE);
    assert_eq!(grown.stdout, grew);
    // The index has the file as it was moved.
    assert_eq!(repo.ok(&["check", "--staged"]).stdout, moved);

    // A file with other content under a new name is a new file.
    repo.write("docs/reference.md", &lines(260).replace("line", "another"));
    let new = repo.epistem(&["check"]);
    assert!(
        new.stdout
            .starts_with("docs/reference.md: error: a new file of 260 lines, "),
        "{new:?}"
    );
}

#[test]
fn a_doc_under_a_skipped_path_has_no_line_limit() {
    let repo = store_with_r();
    repo.commit_all("store");
    repo.write("vendor/lib/README.md", &lines(400));
    repo.write("vendored.md", &lines(400));
    repo.write("CHANGELOG.md", &lines(400));
    repo.write("docs/long.md", &lines(260));
    repo.write(
        "epistem/config.toml",
        "[docs]\nskip = [\"vendor/\", \"CHANGELOG.md\"]\n",
    );
    repo.git(&["add", "--all"]);
    // A path is skipped whole, and a file that only starts with its name is not.
    let rest = "docs/long.md: error: a new file of 260 lines, over the limit of 250 for a doc: ADVICE\n\
                vendored.md: error: a new file of 400 lines, over the limit of 250 for a doc: ADVICE\n\
                2 errors, 0 warnings\n"
        .replace("ADVICE", DOC_ADVICE);
    for mode in [&["check"][..], &["check", "--staged"]] {
        let run = repo.epistem(mode);
        assert_eq!(run.code, 1, "{mode:?}: {run:?}");
        assert_eq!(run.stdout, rest, "{mode:?}");
    }
}

#[test]
fn an_ignore_tag_with_a_reason_exempts_a_doc_and_is_reported() {
    let repo = store_with_r();
    let tag = "<!-- epistem:ignore doc-size: one bring-up procedure, read from start to end -->";
    repo.write(
        "docs/bring-up.md",
        &format!("# Bring-up\n\n{tag}\n\n{}", lines(490)),
    );
    repo.git(&["add", "--all"]);
    for mode in [&["check"][..], &["check", "--staged"]] {
        assert_eq!(
            repo.ok(mode).stdout,
            "0 errors, 0 warnings, 1 doc exempt from doc-size\n",
            "{mode:?}"
        );
    }
    assert_eq!(
        repo.ok(&["check", "--format", "json"]).stdout,
        "{\"findings\":[],\"errors\":0,\"warnings\":0,\"exempt\":[\
         {\"path\":\"docs/bring-up.md\",\"check\":\"doc-size\",\"lines\":494,\
         \"reason\":\"one bring-up procedure, read from start to end\"}]}\n"
    );

    // A tag that a doc shows in a code block is an example. One with no reason, or
    // for a check that has no exemption, is an error wherever it is.
    repo.write(
        "docs/how-to.md",
        &format!("```markdown\n{tag}\n```\n{}", lines(300)),
    );
    repo.write("docs/no-reason.md", "<!-- epistem:ignore doc-size -->\n");
    repo.write(
        "docs/blank.md",
        "Text.\n\n  <!-- epistem:ignore doc-size:   -->\n",
    );
    repo.write(
        "docs/other.md",
        "<!-- epistem:ignore source-drift: the file changes often -->\n",
    );
    repo.git(&["add", "--all"]);
    let invalid = repo.epistem(&["check"]);
    assert_eq!(invalid.code, 1, "{invalid:?}");
    assert_eq!(
        invalid.stdout,
        "docs/blank.md: error: line 3: the `epistem:ignore doc-size` tag gives no reason: write it as `<!-- epistem:ignore doc-size: <reason> -->` [ignore-tag]\n\
         docs/how-to.md: error: a new file of 303 lines, over the limit of 250 for a doc: ADVICE\n\
         docs/no-reason.md: error: line 1: the `epistem:ignore doc-size` tag gives no reason: write it as `<!-- epistem:ignore doc-size: <reason> -->` [ignore-tag]\n\
         docs/other.md: error: line 1: the `epistem:ignore` tag names `source-drift`, and `doc-size` is the only check that a tag can exempt a file from [ignore-tag]\n\
         4 errors, 0 warnings, 1 doc exempt from doc-size\n"
            .replace("ADVICE", DOC_ADVICE)
    );
}

#[test]
fn many_exempt_docs_are_a_warning() {
    let repo = store_with_r();
    let exempt = |name: &str| {
        repo.write(
            &format!("docs/{name}.md"),
            &format!("<!-- epistem:ignore doc-size: the {name} reference -->\n"),
        );
    };
    for name in ["a", "b", "c"] {
        repo.write(&format!("docs/plain-{name}.md"), "Text.\n");
    }
    // One exempt doc is never too many, however few docs there are.
    exempt("one");
    repo.git(&["add", "--all"]);
    assert_eq!(
        repo.ok(&["check"]).stdout,
        "0 errors, 0 warnings, 1 doc exempt from doc-size\n"
    );

    // Two of six is over a quarter. `src/agents_block.md` does not exist here, and
    // `AGENTS.md` is not counted.
    exempt("two");
    repo.write("docs/plain-d.md", "Text.\n");
    repo.git(&["add", "--all"]);
    assert_eq!(
        repo.ok(&["check"]).stdout,
        ".: warning: 2 of 6 docs carry an `epistem:ignore doc-size` tag, which is for a procedure or reference that has to be read whole: read each reason again, and take the tag off a doc that can be cut [ignore-tag]\n\
         0 errors, 1 warning, 2 docs exempt from doc-size\n"
    );
    assert_eq!(repo.epistem(&["check", "--strict"]).code, 1);
}

#[test]
fn a_document_cited_as_a_pdf_by_its_url_is_to_be_stored() {
    let repo = annexed_store_with_r();
    let document = |url: &str| {
        repo.ok(&[
            "stem",
            "add",
            "r",
            "document",
            "title=XYZ1234 product specification",
            "revision=1.8",
            "locator=section 5.2.1",
            "quote=System OFF current, no RAM retention: 0.4 uA (typ)",
            &format!("url={url}"),
        ]);
    };
    // A page can be read where it is. A PDF is a file to keep.
    document("https://example.com/docs/xyz1234/power");
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    document("https://example.com/files/XYZ1234_PS_v1.8.PDF?download=1#page=40");
    assert_eq!(
        repo.ok(&["check"]).stdout,
        "epistem/r.md: warning: stem 2 (document): cites a PDF by its URL and holds no copy of it: download the file and run `epistem artifact add <file> --record r --stem 2` [document-copy]\n\
         0 errors, 1 warning\n"
    );

    // The stem keeps the URL beside the stored copy.
    let source = repo.base().join("XYZ1234_PS_v1.8.pdf");
    fs::write(&source, b"%PDF-1.7 specification").unwrap();
    repo.ok(&[
        "artifact",
        "add",
        source.to_str().unwrap(),
        "--record",
        "r",
        "--stem",
        "2",
    ]);
    let record = repo.read("epistem/r.md");
    assert!(
        record.contains("url = \"https://example.com/files/XYZ1234_PS_v1.8.PDF?download=1#page=40\"\nartifact = \".artifacts/r/XYZ1234_PS_v1.8.pdf\"\nkey = \"SHA256E-s22--"),
        "{record}"
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
}

#[test]
fn a_stem_cites_an_artifact_that_another_record_holds() {
    let repo = annexed_store_with_r();
    repo.ok(&[
        "new",
        "s",
        "--topic",
        "another topic",
        "--confidence",
        "low",
        "--recheck",
        "c",
        "--claim",
        "C.",
    ]);
    for id in ["r", "s"] {
        repo.ok(&[
            "stem",
            "add",
            id,
            "document",
            "title=Rev B schematic",
            "revision=B2",
            "locator=sheet 3",
            "quote=EN: active high, tie to VBAT through 100k",
        ]);
    }
    let source = repo.base().join("schematic.pdf");
    fs::write(&source, b"%PDF-1.7 schematic").unwrap();
    let stored = repo.ok(&[
        "artifact",
        "add",
        source.to_str().unwrap(),
        "--record",
        "r",
        "--stem",
        "1",
    ]);
    let key = key_in(&stored.stdout);

    // The file is stored once, under the record that got it first.
    let shared = repo.ok(&[
        "artifact",
        "add",
        "epistem/.artifacts/r/schematic.pdf",
        "--record",
        "s",
        "--stem",
        "1",
    ]);
    assert_eq!(
        shared.stdout,
        format!(
            "artifact = \".artifacts/r/schematic.pdf\"\nkey = \"{key}\"\nwrote them into stem 1 of epistem/s.md\n"
        )
    );
    assert!(repo.read("epistem/s.md").contains(&format!(
        "artifact = \".artifacts/r/schematic.pdf\"\nkey = \"{key}\"\n"
    )));
    assert!(!repo.root.join("epistem/.artifacts/s").exists());
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    let missing = repo.epistem(&[
        "artifact",
        "add",
        "epistem/.artifacts/r/schematic.pdf",
        "--record",
        "nowhere",
        "--stem",
        "1",
    ]);
    assert_eq!(missing.code, 2, "{missing:?}");
    assert!(
        missing.stderr.contains("no record `nowhere`"),
        "{missing:?}"
    );
}

#[test]
fn a_record_judged_today_is_judged_again_today_after_its_stems_change() {
    let (repo, _) = committed_store();
    let add = |output: &str| {
        repo.ok(&[
            "stem",
            "add",
            "batch-limit",
            "command",
            "run=paylane limits --all",
            &format!("output={output}"),
        ]);
    };
    // The first judgment of the day, and a commit that holds it.
    add("window: 10");
    repo.ok(&["assess", "batch-limit"]);
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    repo.commit_all("judge the record");

    // The stems change later that day. The date of a second judgment is the same.
    add("retries: 3");
    assert_eq!(repo.epistem(&["check"]).checks(), ["confidence-unchanged"]);
    let again = repo.ok(&["assess", "batch-limit"]);
    assert_eq!(
        again.stdout,
        "epistem/batch-limit.md: `confidence` stays `medium`, `assessed` is 2026-11-14\n"
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    repo.git(&["add", "--all"]);
    assert_eq!(
        repo.ok(&["check", "--staged"]).stdout,
        "0 errors, 0 warnings\n"
    );

    // That judgment covers the stems it was made on, and no later ones.
    add("burst: 5");
    assert_eq!(repo.epistem(&["check"]).checks(), ["confidence-unchanged"]);
}

/// The line that follows a recheck that recorded other evidence than the stem held.
fn check_the_claim(id: &str) -> String {
    format!(
        "Check that the claim in the body of epistem/{id}.md still holds with this evidence, and correct it if it does not.\n"
    )
}

#[test]
fn a_quote_that_only_gained_a_link_is_said_to_differ_only_in_links() {
    let repo = Repo::new();
    repo.store();
    repo.write(
        "docs/parts.md",
        "| Part | Role |\n| --- | --- |\n| U4 | 3.3 V regulator |\n",
    );
    repo.record(
        "regulator",
        &source_stem("docs/parts.md", "| U4 | 3.3 V regulator |"),
    );
    repo.commit_all("add the record");

    repo.write(
        "docs/parts.md",
        "| Part | Role |\n| --- | --- |\n| [U4](parts/u4.md) | 3.3 V regulator |\n",
    );
    let requoted = repo.ok(&["stem", "refresh", "regulator", "lines=3"]);
    assert_eq!(
        requoted.stdout,
        format!(
            "stem 1 (source): the quote is replaced\n\
             - | U4 | 3.3 V regulator |\n\
             + | [U4](parts/u4.md) | 3.3 V regulator |\n\
             stem 1 (source): the two differ only in Markdown links\n{}{}",
            check_the_claim("regulator"),
            judge_again("regulator")
        )
    );

    // A word that changed is more than a link.
    repo.write(
        "docs/parts.md",
        "| Part | Role |\n| --- | --- |\n| [U4](parts/u4.md) | 5 V regulator |\n",
    );
    let changed = repo.ok(&["stem", "refresh", "regulator", "lines=3"]);
    assert!(
        !changed.stdout.contains("only in Markdown links"),
        "{changed:?}"
    );
    assert!(
        changed.stdout.contains(&check_the_claim("regulator")),
        "{changed:?}"
    );
}

#[test]
fn a_refresh_asks_for_a_judgment_only_where_the_check_would() {
    // No commit holds the record, so the check compares its stems with nothing.
    let repo = store_with_r();
    repo.ok(&["stem", "add", "r", "command", "run=x", "output=one"]);
    let accepted = repo.epistem_fed(&repo.root, &["stem", "refresh", "r", "--accept"], "two\n");
    assert_eq!(accepted.code, 0, "{accepted:?}");
    assert_eq!(
        accepted.stdout,
        format!(
            "stem 1 (command): the output differs from the record\n- one\n+ two\n\
             `observed` is now 2026-11-14 and `expires` 2026-12-14\n{}",
            check_the_claim("r")
        )
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    // Once a commit holds it, other output is a change that the check reports.
    repo.commit_all("store");
    let accepted = repo.epistem_fed(&repo.root, &["stem", "refresh", "r", "--accept"], "three\n");
    assert!(
        accepted
            .stdout
            .ends_with(&format!("{}{}", check_the_claim("r"), judge_again("r"))),
        "{accepted:?}"
    );
    assert_eq!(repo.epistem(&["check"]).checks(), ["confidence-unchanged"]);
}

#[test]
fn review_lists_the_records_worth_a_second_look() {
    let repo = Repo::new();
    repo.ok(&["init"]);
    repo.write("src/limits.py", "MAX_BATCH = 50\nWINDOW = 10\n");
    repo.write(
        "src/worker.py",
        "# The limit: epistem/batch-limit.md\nsend(batch)\n",
    );
    // Only tracked files are searched for pointers.
    repo.git(&["add", "src"]);
    let quote = |path: &str, text: &str| source_stem(path, text);
    // Pointed to from code and supported, and a second record holds the same quote.
    repo.record("batch-limit", &quote("src/limits.py", "MAX_BATCH = 50"));
    repo.record("same-limit", &quote("src/limits.py", "MAX_BATCH = 50"));
    // Cited by another record, and another quote of the same file: nothing to say.
    repo.record("window", &quote("src/limits.py", "WINDOW = 10"));
    repo.record(
        "derived",
        "\n[[stem]]\nprovenance = \"record\"\nid = \"window\"\n",
    );
    // A low guess that nothing names.
    repo.write(
        "epistem/guess.md",
        &record_text("guess", "low", "").replace("topic of guess", "an unchecked guess"),
    );
    // Stale evidence.
    repo.record("old-output", &command_stem("batch: 100", "2026-11-10"));
    repo.ok(&["index"]);

    let review = repo.ok(&["list", "--review"]);
    assert_eq!(
        review.stdout,
        "guess  [hypothesis]  low  an unchecked guess\n\
         \x20 - no stems: a hypothesis that has not been checked\n\
         \x20 - low confidence\n\
         \x20 - nothing names `epistem/guess.md`: no code, doc, or record points to it\n\
         old-output  [needs-recheck]  medium  topic of old-output\n\
         \x20 - needs a recheck: stem 1 (command): expired on 2026-11-10\n\
         \x20 - nothing names `epistem/old-output.md`: no code, doc, or record points to it\n\
         same-limit  [supported]  medium  topic of same-limit\n\
         \x20 - nothing names `epistem/same-limit.md`: no code, doc, or record points to it\n\
         \x20 - stem 1 (source) holds the same evidence as a stem of `batch-limit`: check that they are not one finding\n\
         batch-limit  [supported]  medium  topic of batch-limit\n\
         \x20 - stem 1 (source) holds the same evidence as a stem of `same-limit`: check that they are not one finding\n\
         derived  [supported]  medium  topic of derived\n\
         \x20 - nothing names `epistem/derived.md`: no code, doc, or record points to it\n\
         Each line is a reason to read the record again, not a verdict. Delete or merge a record only after reading it.\n"
    );
    // The pointers it finds do not depend on how the user has git print matches.
    repo.user_config(GREP_CONFIG);
    assert_eq!(repo.ok(&["list", "--review"]).stdout, review.stdout);

    // A store where nothing stands out prints nothing.
    let clean = Repo::new();
    clean.ok(&["init"]);
    assert_eq!(clean.ok(&["list", "--review"]).stdout, "");
    let both = repo.epistem(&["list", "--review", "--state", "supported"]);
    assert_eq!(both.code, 2, "{both:?}");
}

#[test]
fn init_in_a_linked_worktree_sets_up_git_annex_in_the_main_worktree() {
    let repo = Repo::new();
    repo.git(&["commit", "--quiet", "--allow-empty", "--message", "start"]);
    let worktree = repo.base().join("worktree");
    repo.git(&[
        "worktree",
        "add",
        "--quiet",
        worktree.to_str().unwrap(),
        "-b",
        "side",
    ]);

    let init = repo.epistem_in(&worktree, &["init"]);
    assert_eq!(init.code, 0, "{init:?}");
    assert!(
        init.stdout
            .contains("initialized git-annex in the main worktree, which holds the hooks\n"),
        "{init:?}"
    );
    // git reads the hooks of every worktree from the main git directory.
    let hook = fs::read_to_string(repo.root.join(".git/hooks/pre-commit")).unwrap();
    assert!(hook.contains("git annex pre-commit"), "{hook}");
    assert!(
        !repo
            .root
            .join(".git/worktrees/worktree/hooks/pre-commit")
            .exists()
    );
    assert!(worktree.join("epistem").is_dir());
    let check = repo.epistem_in(&worktree, &["check"]);
    assert_eq!(
        (check.code, check.stdout.as_str()),
        (0, "0 errors, 0 warnings\n"),
        "{check:?}"
    );
}

#[test]
fn init_says_when_a_hook_file_kept_git_annex_from_adding_its_own() {
    let repo = Repo::new();
    let hook = repo.root.join(".git/hooks/pre-commit");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\nmake check\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();

    let init = repo.ok(&["init"]);
    assert!(
        init.stdout
            .contains("git-annex did not add its pre-commit hook, because `"),
        "{init:?}"
    );
    assert!(
        init.stdout
            .contains("add the line `git annex pre-commit .` to the hook."),
        "{init:?}"
    );

    // The hook that the pre-commit framework keeps as `pre-commit.legacy` counts.
    let kept = hook.with_extension("legacy");
    fs::write(&kept, "#!/bin/sh\ngit annex pre-commit .\n").unwrap();
    assert!(!repo.ok(&["init"]).stdout.contains("did not add"));
    fs::remove_file(&kept).unwrap();
    fs::write(&hook, "#!/bin/sh\ngit annex pre-commit .\nmake check\n").unwrap();
    assert!(!repo.ok(&["init"]).stdout.contains("did not add"));
}

#[test]
fn revise_changes_the_parts_of_a_record_that_are_given() {
    let repo = Repo::new();
    repo.store();
    repo.record("batch-limit", "");
    let revised = repo.ok(&[
        "revise",
        "batch-limit",
        "--claim",
        "The batch limit is 40.",
        "--topic",
        "the batch limit",
    ]);
    assert_eq!(
        revised.stdout,
        "changed the topic and the claim of epistem/batch-limit.md\nwrote its line in AGENTS.md\n"
    );
    let text = repo.read("epistem/batch-limit.md");
    assert!(text.contains("topic = \"the batch limit\"\n"), "{text}");
    assert!(
        text.ends_with("+++\n\nThe batch limit is 40.\n\nThe reason for the confidence.\n"),
        "{text}"
    );
    assert!(
        repo.read("AGENTS.md")
            .contains("- `epistem/batch-limit.md`: the batch limit\n")
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    // The confidence of a record that a commit holds was judged for the claim it had.
    repo.commit_all("add the record");
    let reason = repo.ok(&[
        "revise",
        "batch-limit",
        "--reason",
        "Low: a remark.",
        "--recheck",
        "Read the config.",
    ]);
    assert_eq!(
        reason.stdout,
        "changed the recheck and the reason of epistem/batch-limit.md\n"
    );
    let claim = repo.ok(&["revise", "batch-limit", "--claim", "The batch limit is 50."]);
    assert_eq!(
        claim.stdout,
        format!(
            "changed the claim of epistem/batch-limit.md\n{}",
            judge_again("batch-limit")
        )
    );
    let text = repo.read("epistem/batch-limit.md");
    assert!(text.contains("recheck = \"Read the config.\"\n"), "{text}");
    assert!(
        text.ends_with("+++\n\nThe batch limit is 50.\n\nLow: a remark.\n"),
        "{text}"
    );

    // Nothing is written when the record would then fail the check.
    let long = "x".repeat(81);
    let refused = repo.epistem(&["revise", "batch-limit", "--topic", &long]);
    assert_eq!(refused.code, 2, "{refused:?}");
    assert!(
        refused
            .stderr
            .contains("epistem/batch-limit.md was not changed"),
        "{refused:?}"
    );
    assert!(refused.stderr.contains("[budget]"), "{refused:?}");
    assert_eq!(repo.read("epistem/batch-limit.md"), text);
    let nothing = repo.epistem(&["revise", "batch-limit"]);
    assert_eq!(nothing.code, 2, "{nothing:?}");
    assert!(nothing.stderr.contains("nothing to change"), "{nothing:?}");
    let absent = repo.epistem(&["revise", "no-such", "--claim", "A claim."]);
    assert_eq!(absent.code, 2, "{absent:?}");
}

#[test]
fn a_stem_is_removed_and_the_ones_after_it_move_up() {
    let repo = Repo::new();
    repo.store();
    repo.write("src/limits.py", "BATCH = 50\nWINDOW = 10\n");
    let batch = source_stem("src/limits.py", "BATCH = 50");
    let window = source_stem("src/limits.py", "WINDOW = 10");
    let output = command_stem("batch: 50", "2026-12-01");
    repo.record("batch-limit", &format!("{batch}{output}{window}"));
    repo.git(&["add", "--all"]);

    let removed = repo.ok(&["stem", "remove", "batch-limit", "2"]);
    assert_eq!(
        removed.stdout,
        "removed stem 2 (command) from epistem/batch-limit.md\n\
         The stems after it are now numbered from 2.\n"
    );
    assert_eq!(
        repo.read("epistem/batch-limit.md"),
        record_text("batch-limit", "medium", &format!("{batch}{window}"))
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    let absent = repo.epistem(&["stem", "remove", "batch-limit", "3"]);
    assert_eq!(absent.code, 2, "{absent:?}");
    assert!(
        absent
            .stderr
            .contains("epistem/batch-limit.md has no stem 3: its stems are numbered from 1 to 2"),
        "{absent:?}"
    );

    // The evidence of a record that a commit holds changed, so it is judged again.
    repo.commit_all("add the record");
    let last = repo.ok(&["stem", "remove", "batch-limit", "2"]);
    assert_eq!(
        last.stdout,
        format!(
            "removed stem 2 (source) from epistem/batch-limit.md\n{}",
            judge_again("batch-limit")
        )
    );
    repo.ok(&["assess", "batch-limit"]);
    let only = repo.ok(&["stem", "remove", "batch-limit", "1"]);
    assert!(
        only.stdout
            .contains("The record has no stems now, and is listed as a hypothesis.\n"),
        "{only:?}"
    );
    assert!(
        repo.ok(&["list", "--state", "hypothesis"])
            .stdout
            .starts_with("batch-limit  [hypothesis]")
    );
}

#[test]
fn a_pointer_to_a_record_that_does_not_exist_is_a_warning() {
    let repo = store_with_r();
    repo.write(
        "src/limits.py",
        "# Why 50: epistem/batch-limit.md\nBATCH = 50  # see epistem/r.md\nNAME = \"epistem/gone.md\"\n",
    );
    repo.write(
        "docs/limits.md",
        "The limit has [a reason](../epistem/batch-limit.md), and so does the\n\
         window (`epistem/window.md`).\n\n\
         ```text\nepistem/example.md: error: an example\n```\n\n\
         A copy is in docs/epistem/other.md.\n",
    );
    repo.git(&["add", "--all"]);
    let warning = |path: &str, line: usize, id: &str| {
        format!(
            "{path}: warning: line {line} names `epistem/{id}.md`, and the store has no such record: correct the name, or write the record [dangling-pointer]\n"
        )
    };
    let both = format!(
        "{}{}{}0 errors, 3 warnings\n",
        warning("docs/limits.md", 1, "batch-limit"),
        warning("docs/limits.md", 2, "window"),
        warning("src/limits.py", 1, "batch-limit"),
    );
    for mode in [&["check"][..], &["check", "--staged"]] {
        assert_eq!(repo.ok(mode).stdout, both, "{mode:?}");
    }
    // What the search finds does not depend on how the user has git print matches.
    repo.user_config(GREP_CONFIG);
    for mode in [&["check"][..], &["check", "--staged"]] {
        assert_eq!(repo.ok(mode).stdout, both, "{mode:?}");
    }

    // The record that a pointer names settles it. A path under `skip` is not searched.
    repo.ok(&[
        "new",
        "batch-limit",
        "--topic",
        "the batch limit",
        "--confidence",
        "low",
        "--recheck",
        "c",
        "--claim",
        "C.",
    ]);
    assert_eq!(
        repo.ok(&["check"]).stdout,
        format!(
            "{}0 errors, 1 warning\n",
            warning("docs/limits.md", 2, "window")
        )
    );
    repo.write("epistem/config.toml", "[pointers]\nskip = [\"docs/\"]\n");
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    // A staged run reads the index, which has neither the new record nor the config yet.
    assert_eq!(repo.ok(&["check", "--staged"]).stdout, both);
    repo.git(&["add", "--all"]);
    assert_eq!(
        repo.ok(&["check", "--staged"]).stdout,
        "0 errors, 0 warnings\n"
    );
}

/// Runs `epistem stem add r` with each list of arguments and expects the message beside
/// it, with nothing added to the record.
#[track_caller]
fn assert_stem_add_refuses(repo: &Repo, cases: &[(Vec<&str>, String)]) {
    let before = repo.read("epistem/r.md");
    for (arguments, expected) in cases {
        let run = repo.epistem_fed(
            &repo.root,
            &[&["stem", "add", "r"], arguments.as_slice()].concat(),
            "",
        );
        assert_eq!(
            (run.code, run.stderr.as_str(), run.stdout.as_str()),
            (2, expected.as_str(), ""),
            "{arguments:?}"
        );
    }
    assert_eq!(repo.read("epistem/r.md"), before);
}

#[test]
fn stem_add_says_which_argument_it_cannot_use() {
    let repo = store_with_r();
    repo.write("notes.txt", "one\ntwo\n");
    let refused = |message: &str| format!("epistem: {message}\n");
    let cases = vec![
        (
            vec!["command", "run"],
            refused("`run` is not a field: write it as name=value"),
        ),
        (
            vec!["command", "=x"],
            refused("`=x` has no field name: write it as name=value"),
        ),
        (
            vec!["command", "provenance=source", "run=x", "output=o"],
            refused("`provenance` is not a field: it is the argument before the fields"),
        ),
        (
            vec!["command", "run=a", "run=b", "output=o"],
            refused("`run` is given twice"),
        ),
        (
            vec!["source", "path=notes.txt", "lines=1", "lines=2"],
            refused("`lines` is given twice"),
        ),
        (
            vec!["command", "run=x", "output=o", "lines=3"],
            refused("`lines=` quotes a file and is for a `source` stem"),
        ),
        (
            vec!["command", "run=x", "output=o", "sha256=auto"],
            refused("`sha256=auto` needs `path=<file>`"),
        ),
        (
            vec!["source", "lines=1"],
            refused(
                "`lines=` needs `path=<file>`, or `rev=<commit>` to quote the commit's message",
            ),
        ),
        (
            vec!["source", "path=notes.txt", "lines=x"],
            refused("`lines=x` is not a line number or a range such as 12 or 12-18"),
        ),
        (
            vec!["source", "path=notes.txt", "lines=9"],
            refused("`notes.txt` has 2 lines, fewer than 9"),
        ),
        (
            vec!["source", "path=notes.txt", "lines=1", "quote=one"],
            refused("`lines=` and `quote=` both give the quote: use one"),
        ),
    ];
    assert_stem_add_refuses(&repo, &cases);
}

#[test]
fn stem_add_reports_a_stem_that_the_check_would_reject_in_the_words_of_the_check() {
    let repo = store_with_r();
    repo.write("notes.txt", "one\ntwo\n");
    let not_added = |findings: &[&str]| {
        let lines: Vec<String> = findings
            .iter()
            .map(|finding| format!("epistem/r.md: error: stem 1 {finding}\n"))
            .collect();
        format!(
            "epistem: the stem was not added to epistem/r.md:\n{}",
            lines.concat()
        )
    };
    let samples = |value: &'static str| {
        vec![
            "measurement",
            "instrument=i",
            "method=m",
            "value=v",
            "uncertainty=u",
            "by=b",
            value,
        ]
    };
    let not_a_count =
        not_added(&["(measurement): `samples` must be an integer of at least 1 [stem-field]"]);
    let cases = vec![
        (
            vec!["command", "nonsense=x", "run=x", "output=o"],
            not_added(&["(command): unknown field `nonsense` [stem-field]"]),
        ),
        // A field name is spelled in lowercase.
        (
            vec!["command", "Run=x", "output=o"],
            not_added(&[
                "(command): unknown field `Run` [stem-field]",
                "(command): missing required field `run` [stem-field]",
            ]),
        ),
        (
            vec!["command", "run=", "output=o"],
            not_added(&["(command): `run` is empty [stem-field]"]),
        ),
        (
            vec!["command", "run=x", "output="],
            not_added(&["(command): `output` is empty [stem-field]"]),
        ),
        (
            vec!["command", "run=x", "output=o", "observed=tomorrow"],
            not_added(&["(command): `observed` must be a date in YYYY-MM-DD form [stem-field]"]),
        ),
        (
            vec!["command", "run=x", "output=o", "expires=2026-11-01"],
            not_added(&[
                "(command): `expires` (2026-11-01) is before `observed` (2026-11-14) [stem-field]",
            ]),
        ),
        (samples("samples=three"), not_a_count.clone()),
        (samples("samples=1.5"), not_a_count.clone()),
        (samples("samples=-1"), not_a_count.clone()),
        (samples("samples=0"), not_a_count),
        (
            vec!["record", "id=nope"],
            not_added(&["(record): record `nope` does not exist [premise-missing]"]),
        ),
        (
            vec!["record", "id="],
            not_added(&["(record): `id` is empty [stem-field]"]),
        ),
        (
            vec!["post", "url=u", "quote=q", "extra="],
            not_added(&["(post): unknown field `extra` [stem-field]"]),
        ),
        (
            vec!["source", "path=notes.txt"],
            not_added(&[
                "(source): missing `quote`, or `sha256` for a file that cannot be quoted, or `absent` for a text the file does not have [stem-field]",
            ]),
        ),
        (
            vec!["source", "path=notes.txt", "quote=three"],
            not_added(&["(source): the quote is not in `notes.txt` [source-drift]"]),
        ),
        (
            vec!["document", "title=t", "revision=1", "locator=l"],
            not_added(&[
                "(document): missing `quote`, or `reading` for what was read from a figure [stem-field]",
            ]),
        ),
    ];
    assert_stem_add_refuses(&repo, &cases);
}

#[test]
fn records_created_at_the_same_time_are_all_listed_in_the_block() {
    let repo = store_with_r();
    let create = |id: String, topic: String| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_epistem"));
        command
            .current_dir(&repo.root)
            .args(["new", &id, "--topic", &topic])
            .args(["--confidence", "low", "--recheck", "c", "--claim", "C."])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        repo.isolate(&mut command);
        command.spawn().unwrap()
    };
    let children: Vec<_> = (0..8)
        .map(|number| create(format!("n{number}"), format!("topic {number}")))
        .collect();
    for child in children {
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let block = repo.read("AGENTS.md");
    for number in 0..8 {
        let line = format!("- `epistem/n{number}.md`: topic {number}\n");
        assert!(block.contains(&line), "{block}");
    }
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    // Of two commands that create the same record, one does and the other says so.
    let same: Vec<_> = ["first", "second"]
        .map(|topic| create("same".to_owned(), topic.to_owned()))
        .into_iter()
        .map(|child| child.wait_with_output().unwrap())
        .collect();
    let refused: Vec<_> = same
        .iter()
        .filter(|output| !output.status.success())
        .collect();
    assert_eq!(refused.len(), 1, "{same:?}");
    assert_eq!(
        String::from_utf8_lossy(&refused[0].stderr),
        "epistem: epistem/same.md already exists\n"
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
}

#[test]
fn a_write_that_is_cut_off_leaves_the_files_as_they_were() {
    use std::os::unix::process::ExitStatusExt;

    let repo = store_with_r();
    let files = || (repo.read("epistem/r.md"), repo.read("AGENTS.md"));
    let before = files();
    let writes: [&[&str]; 4] = [
        &["stem", "add", "r", "command", "run=x", "output=o"],
        &["assess", "r"],
        &["revise", "r", "--topic", "another topic"],
        &[
            "new",
            "other",
            "--topic",
            "t",
            "--confidence",
            "low",
            "--recheck",
            "c",
            "--claim",
            "C.",
        ],
    ];
    for write in writes {
        // With a file size limit of 0 blocks, the first write to a file ends the
        // process, as a full disk or a kill would at that point.
        let mut command = Command::new("sh");
        command
            .current_dir(&repo.root)
            .args(["-c", "ulimit -f 0 && exec \"$@\"", "sh"])
            .arg(env!("CARGO_BIN_EXE_epistem"))
            .args(write)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        repo.isolate(&mut command);
        let status = command.status().unwrap();
        // SIGXFSZ is signal 25. Where it is ignored, the write fails and epistem says so.
        assert!(
            status.signal() == Some(25) || status.code() == Some(2),
            "{write:?}: {status:?}"
        );
        assert_eq!(files(), before, "{write:?}");
    }
    assert!(!repo.root.join("epistem/other.md").exists());

    // A stopped command leaves its temporary file, which the check points out.
    let run = repo.ok(&["check"]);
    assert!(
        run.checks().iter().all(|check| *check == "temporary-file"),
        "{run:?}"
    );
    // The lock went with the process, and the next write goes through.
    repo.ok(&["stem", "add", "r", "command", "run=x", "output=o"]);
}

#[test]
fn a_command_says_that_git_cannot_be_run() {
    let mut repo = store_with_r();
    let empty = repo.base().join("no-programs");
    fs::create_dir(&empty).unwrap();
    repo.path = Some(empty.to_str().unwrap().to_owned());
    let commands: [&[&str]; 3] = [
        &["check"],
        &["list"],
        &["stem", "add", "r", "command", "run=x", "output=o"],
    ];
    for command in commands {
        let run = repo.epistem(command);
        assert_eq!(
            (run.code, run.stderr.as_str(), run.stdout.as_str()),
            (
                2,
                "epistem: cannot run `git`: No such file or directory (os error 2)\n",
                ""
            ),
            "{command:?}"
        );
    }
}

/// A `PATH` whose `git` fails every call with the subcommand and first argument
/// `failing`, as git does for an object it cannot read, and passes any other call to the
/// real git.
fn path_with_failing_git(repo: &Repo, failing: &str) -> String {
    let path = std::env::var("PATH").unwrap();
    let real = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|candidate| candidate.is_file())
        .unwrap();
    let bin = repo
        .base()
        .join(format!("git-failing-{}", failing.replace(' ', "-")));
    fs::create_dir(&bin).unwrap();
    let script = bin.join("git");
    // epistem runs `git -C <directory> <subcommand> <argument> ...`.
    fs::write(
        &script,
        format!(
            "#!/bin/sh\ncase \"$3 $4\" in\n  '{failing}') echo 'fatal: unable to read the object' >&2; exit 128 ;;\nesac\nexec {} \"$@\"\n",
            real.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    format!("{}:{path}", bin.display())
}

#[test]
fn a_file_that_git_cannot_read_is_a_failure_and_not_a_file_that_is_absent() {
    let (mut repo, _) = committed_store();
    // The evidence changes and the confidence is not judged again, which the check
    // finds by reading the record as the last commit has it.
    let accepted = repo.epistem_fed(
        &repo.root,
        &["stem", "refresh", "batch-limit", "1", "--accept"],
        "batch: 50\n",
    );
    assert_eq!(accepted.code, 0, "{accepted:?}");
    assert_eq!(repo.epistem(&["check"]).checks(), ["confidence-unchanged"]);
    let before = repo.read("epistem/batch-limit.md");

    repo.path = Some(path_with_failing_git(&repo, "cat-file blob"));
    let failure = "epistem: `git cat-file blob HEAD:epistem/batch-limit.md` failed: fatal: unable to read the object\n";
    let commands: [&[&str]; 3] = [
        &["check"],
        &["check", "--base", "HEAD"],
        // It asks whether a commit holds the record, and writes nothing without an answer.
        &["stem", "add", "batch-limit", "command", "run=x", "output=o"],
    ];
    for command in commands {
        let run = repo.epistem(command);
        assert_eq!(
            (run.code, run.stdout.as_str(), run.stderr.as_str()),
            (2, "", failure),
            "{command:?}"
        );
    }
    assert_eq!(repo.read("epistem/batch-limit.md"), before);
}

#[test]
fn a_commit_that_git_cannot_look_up_is_a_failure_and_not_a_commit_that_is_absent() {
    let (mut repo, _) = committed_store();
    repo.write("src/limits.py", "MAX_BATCH = 50\n");
    repo.commit_all("add the limits");
    let before = repo.read("epistem/batch-limit.md");
    let pinned = [
        "stem",
        "add",
        "batch-limit",
        "source",
        "rev=no-such-branch",
        "path=src/limits.py",
        "lines=1",
    ];
    let absent = repo.epistem(&pinned);
    assert_eq!(
        (absent.code, absent.stderr.as_str()),
        (
            2,
            "epistem: `rev=no-such-branch` does not name a commit in this repository\n"
        )
    );

    repo.path = Some(path_with_failing_git(&repo, "rev-parse --verify"));
    let failure = "epistem: `git rev-parse --verify --quiet --end-of-options no-such-branch^{commit}` failed: fatal: unable to read the object\n";
    let commands: [&[&str]; 2] = [&pinned, &["check", "--base", "no-such-branch"]];
    for command in commands {
        let run = repo.epistem(command);
        assert_eq!(
            (run.code, run.stdout.as_str(), run.stderr.as_str()),
            (2, "", failure),
            "{command:?}"
        );
    }
    assert_eq!(repo.read("epistem/batch-limit.md"), before);
}

#[test]
fn root_names_another_repository_than_the_one_whose_hook_runs_the_command() {
    // The repository of the hook: a store that is not staged.
    let repo = store_with_r();
    repo.write("notes.txt", "a note\n");
    repo.git(&["add", "notes.txt"]);
    // The repository that `--root` names: a store that is committed.
    let other = repo.base().join("other");
    fs::create_dir_all(other.join("epistem")).unwrap();
    let other_root = other.to_str().unwrap();
    repo.git(&["init", "--quiet", "--initial-branch=main", other_root]);
    let in_other = |args: &[&str]| repo.epistem(&[&["--root", other_root], args].concat());
    assert_eq!(in_other(&["index"]).code, 0);
    let created = in_other(&[
        "new",
        "elsewhere",
        "--topic",
        "a record of the other repository",
        "--confidence",
        "low",
        "--recheck",
        "c",
        "--claim",
        "C.",
    ]);
    assert_eq!(created.code, 0, "{created:?}");
    repo.git(&["-C", other_root, "add", "--all"]);
    repo.git(&["-C", other_root, "commit", "--quiet", "--message", "store"]);

    // What git gives a hook: in a linked worktree the repository and its index, and in
    // the main worktree the index alone (`epistem/git-hook-environment.md`).
    let git_dir = repo.root.join(".git");
    let index = git_dir.join("index");
    let hooks: [&[(&str, &str)]; 2] = [
        &[
            ("GIT_DIR", git_dir.to_str().unwrap()),
            ("GIT_INDEX_FILE", index.to_str().unwrap()),
        ],
        &[("GIT_INDEX_FILE", index.to_str().unwrap())],
    ];
    for variables in hooks {
        let staged = repo.epistem_with(&["--root", other_root, "check", "--staged"], variables);
        assert_eq!(
            (staged.code, staged.stdout.as_str(), staged.stderr.as_str()),
            (0, "0 errors, 0 warnings\n", ""),
            "{variables:?}"
        );
        let listed = repo.epistem_with(&["--root", other_root, "list"], variables);
        assert_eq!(
            listed.stdout,
            "elsewhere  [hypothesis]  low  a record of the other repository\n"
        );
    }
}

#[test]
fn root_in_the_repository_of_the_hook_keeps_the_index_of_the_commit() {
    let repo = store_with_r();
    // The index of the commit that is being made holds the store, as for
    // `git commit --all`, and the repository's own index holds nothing.
    let index = repo.root.join(".git/next-index.lock");
    let index = index.to_str().unwrap();
    let mut add = Command::new("git");
    add.current_dir(&repo.root)
        .args(["add", "epistem", "AGENTS.md"]);
    repo.isolate(&mut add);
    assert!(add.env("GIT_INDEX_FILE", index).status().unwrap().success());

    let root = repo.root.to_str().unwrap();
    let staged = ["--root", root, "check", "--staged"];
    let from_the_hook = repo.epistem_with(&staged, &[("GIT_INDEX_FILE", index)]);
    assert_eq!(
        (from_the_hook.code, from_the_hook.stdout.as_str()),
        (0, "0 errors, 0 warnings\n"),
        "{from_the_hook:?}"
    );
    let by_hand = repo.epistem(&staged);
    assert_eq!(
        by_hand.stdout,
        "the index holds no store files, so no record is part of the commit: run `git add epistem AGENTS.md`\n"
    );
}

#[test]
fn list_and_show_call_a_record_invalid_where_the_check_reports_an_error_in_it() {
    let repo = store_with_r();
    repo.write(".gitignore", "ignored.txt\n");
    repo.write("ignored.txt", "a fact\n");
    repo.write("docs/Notes.txt", "a fact\n");
    repo.git(&["add", ".gitignore", "docs"]);
    // Each record reads as a complete one. What is wrong with it shows only beside the
    // repository and the date: a file that no commit can hold, and a day to come.
    repo.record("ignored", &source_stem("ignored.txt", "a fact"));
    repo.record("misspelled", &source_stem("docs/notes.txt", "a fact"));
    let later = command_stem("batch: 100", "2026-12-20").replace("2026-11-01", "2026-11-20");
    repo.record("later", &later);
    repo.record(
        "rests-on-it",
        "\n[[stem]]\nprovenance = \"record\"\nid = \"later\"\n",
    );

    let check = repo.epistem(&["check"]);
    assert_eq!(check.code, 1, "{check:?}");
    let ignored = "stem 1 (source): `ignored.txt` is ignored by git, so no commit can hold it";
    let later =
        "stem 1 (command): `observed` is 2026-11-20, more than a day after today (2026-11-14)";
    let misspelled = "stem 1 (source): `docs/notes.txt` is spelled `docs/Notes.txt` in the repository: cite it under that name";
    assert_eq!(
        check.stdout,
        format!(
            "epistem/ignored.md: error: {ignored} [stem-field]\n\
             epistem/later.md: error: {later} [stem-field]\n\
             epistem/misspelled.md: error: {misspelled} [stem-field]\n\
             3 errors, 0 warnings\n"
        )
    );

    let invalid = "ignored  [invalid]  medium  topic of ignored\n\
                   later  [invalid]  medium  topic of later\n\
                   misspelled  [invalid]  medium  topic of misspelled\n";
    assert_eq!(
        repo.ok(&["list"]).stdout,
        format!(
            "{invalid}r  [hypothesis]  low  a topic\n\
             rests-on-it  [needs-recheck]  medium  topic of rests-on-it\n"
        )
    );
    assert_eq!(repo.ok(&["list", "--state", "invalid"]).stdout, invalid);
    // The reason is the finding of the check.
    for (id, reason) in [
        ("ignored", ignored),
        ("later", later),
        ("misspelled", misspelled),
    ] {
        let shown = repo.ok(&["show", id]).stdout;
        let head = format!("{id} [invalid] confidence: medium\n- {reason}\n\n+++\n");
        assert!(shown.starts_with(&head), "{shown}");
    }
    let shown = repo.ok(&["show", "rests-on-it"]).stdout;
    assert!(
        shown.starts_with(
            "rests-on-it [needs-recheck] confidence: medium\n\
             - stem 1 (record): record `later` is invalid\n"
        ),
        "{shown}"
    );
}
