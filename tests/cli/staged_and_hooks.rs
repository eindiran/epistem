//! `epistem check --staged` and `--agent-hook`, the git hook, and a command that a
//! hook runs.

use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{fs, thread};

use crate::harness::{Repo, command_stem, committed_store, record_text, source_stem, store_with_r};

/// A record with a broken `confidence`, as the format check reports it.
const BAD_CONFIDENCE: &str = "epistem/batch-limit.md: error: `confidence` is `certain`, expected one of low, medium, high [record-format]\n\
                              1 error, 0 warnings\n";

/// The line that ends an agent-hook report when it sends the agent back to work.
const RECHECK_LINE: &str = "Fix these, then run `epistem check` again and fix what it reports before you finish: correcting a stem can raise a new finding.\n";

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
