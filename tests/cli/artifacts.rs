//! Artifacts and git-annex: `epistem init`, `artifact add`, `artifact get`, and the
//! artifact checks. Every test here needs git-annex.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::harness::{
    ARTIFACT, ARTIFACT_PATH, Repo, annexed_store_with_r, artifact_stem, key_in, record_text,
    source_stem,
};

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
