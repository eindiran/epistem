//! End-to-end tests: run the built `epistem` binary against throwaway git repositories.
//!
//! Each test gets its own temporary directory holding a repository, a home directory, and
//! a git configuration file, so the tests do not read the user's git settings. They need
//! `git` and a git-annex of at least the minimum version on `PATH`, and `bash` for the
//! measurement script.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use tempfile::TempDir;

/// The date the tests run on, so that expiry does not depend on the calendar.
const TODAY: &str = "2026-11-14";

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

    fn isolate(&self, command: &mut Command) {
        command
            .env("HOME", self.base().join("home"))
            .env("GIT_CONFIG_GLOBAL", self.base().join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("EPISTEM_TODAY", &self.today);
    }

    /// Runs git in the repository and returns its standard output. Panics on failure.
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
        let mut command = Command::new(env!("CARGO_BIN_EXE_epistem"));
        command.current_dir(dir).args(args);
        self.isolate(&mut command);
        if let Some(path) = &self.path {
            command.env("PATH", path);
        }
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

    /// Runs `epistem` and requires it to exit with 0.
    fn ok(&self, args: &[&str]) -> Run {
        let run = self.epistem(args);
        assert_eq!(run.code, 0, "epistem {args:?}: {run:?}");
        run
    }

    fn write(&self, path: &str, content: &str) {
        let full = self.root.join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, content).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.root.join(path)).unwrap()
    }

    fn commit_all(&self, message: &str) {
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "--message", message]);
    }

    /// Writes a record and regenerates the index.
    fn record(&self, id: &str, stems: &str) {
        self.write(
            &format!("epistem/{id}.md"),
            &record_text(id, "medium", stems),
        );
        self.ok(&["index"]);
    }

    /// Adds `bytes` as the artifact `capture.bin` of `record` and returns its key.
    fn add_artifact(&self, record: &str, bytes: &[u8]) -> String {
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
    assert_eq!(missing.checks(), ["artifact-key"]);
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
    repo.add_artifact("sleep-current", b"an annexed capture");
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
    assert!(get.stderr.contains("not available"), "{get:?}");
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
    let no_record = repo.epistem(&["artifact", "add", source]);
    assert_eq!(no_record.code, 2, "{no_record:?}");
    assert!(
        no_record.stderr.contains("--record <id> is required"),
        "{no_record:?}"
    );

    let bad_record = repo.epistem(&["artifact", "add", source, "--record", "Not A Slug"]);
    assert_eq!(bad_record.code, 2, "{bad_record:?}");

    repo.ok(&["artifact", "add", source, "--record", "sleep-current"]);
    let again = repo.epistem(&["artifact", "add", source, "--record", "sleep-current"]);
    assert_eq!(again.code, 2, "{again:?}");
    assert!(again.stderr.contains("already exists"), "{again:?}");

    // A file placed in the store by hand is annexed where it is.
    repo.write("epistem/.artifacts/sleep-current/second.bin", "more bytes");
    let second = "epistem/.artifacts/sleep-current/second.bin";
    let other_record = repo.epistem(&["artifact", "add", second, "--record", "other-record"]);
    assert_eq!(other_record.code, 2, "{other_record:?}");
    assert!(
        other_record.stderr.contains("does not match --record"),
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
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
}

/// A directory holding a `git-annex` that reports `version` and fails on anything else.
fn fake_annex(repo: &Repo, version: &str) -> PathBuf {
    let bin = repo.base().join("bin");
    fs::create_dir(&bin).unwrap();
    let script = bin.join("git-annex");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\nif [ \"$1\" = version ]; then echo {version}; exit 0; fi\necho \"unexpected call: $*\" >&2\nexit 1\n"
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

#[test]
fn a_git_annex_older_than_the_minimum_is_an_error() {
    let mut repo = Repo::new();
    repo.ok(&["init"]);
    repo.record("sleep-current", "");
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    let bin = fake_annex(&repo, "10.20261025");
    repo.path = Some(format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap()
    ));

    let check = repo.epistem(&["check"]);
    assert_eq!(check.code, 1, "{check:?}");
    assert_eq!(check.checks(), ["annex-version"]);
    assert!(
        check
            .stdout
            .contains("git-annex 10.20261025 is older than the minimum 10.20261026")
    );

    let init = repo.epistem(&["init"]);
    assert_eq!(init.code, 2, "{init:?}");
    assert!(init.stderr.contains("older than the minimum"), "{init:?}");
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
fn changed_stems_with_the_same_confidence_are_a_warning() {
    let repo = Repo::new();
    repo.ok(&["init"]);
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
    let run = repo.ok(&["check"]);
    assert_eq!(run.checks(), ["confidence-unchanged"]);
    assert!(
        run.stdout.contains("`confidence` is still `medium`"),
        "{run:?}"
    );

    repo.write(
        "epistem/batch-limit.md",
        &record_text("batch-limit", "high", &rewritten),
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    // Against a base that already has the new stems there is nothing to report.
    repo.write(
        "epistem/batch-limit.md",
        &record_text("batch-limit", "medium", &rewritten),
    );
    repo.commit_all("recheck the limit");
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    assert_eq!(
        repo.ok(&["check", "--base", "HEAD~1"]).checks(),
        ["confidence-unchanged"]
    );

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
    repo.ok(&["init"]);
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
        "epistem/batch-limit.md: error: stem 1 (source): the quote is not in `src/limits.py` [source-drift]\n1 error, 0 warnings\n"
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
    repo.ok(&["init"]);
    repo.record("batch-limit", &command_stem("batch: 50", "2026-12-01"));
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    repo.today = "2026-12-02".to_owned();
    let run = repo.ok(&["check"]);
    assert_eq!(
        run.stdout,
        "epistem/batch-limit.md: warning: stem 1 (command): expired on 2026-12-01 [stem-expired]\n0 errors, 1 warning\n"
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
    repo.ok(&["init"]);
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
    repo.ok(&["init"]);
    let bad = repo.epistem(&["new", "Sleep_Current", "--topic", "t"]);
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
    ]);
    let before = repo.read("epistem/sleep-current.md");
    assert!(
        before.contains("confidence = \"low\"\nrecheck = \"Measure it.\"\n"),
        "{before}"
    );
    let again = repo.epistem(&["new", "sleep-current", "--topic", "another"]);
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

    repo.git(&["config", "--unset", "annex.dotfiles"]);
    repo.ok(&["init"]);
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
    repo.ok(&["init"]);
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
    repo.ok(&["init"]);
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
    repo.ok(&["init"]);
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
    repo.ok(&["init"]);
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
        "epistem/annex.md: warning: stem 1 (command): expired on 2026-11-01 [stem-expired]\n\
         epistem/annex-linux.md: warning: stem 1 (command): expired on 2026-11-01 [stem-expired]\n\
         0 errors, 2 warnings\n"
    );
}

#[test]
fn the_topic_limit_does_not_depend_on_the_length_of_the_id() {
    let repo = Repo::new();
    repo.ok(&["init"]);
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
