//! `epistem check` on the work tree: its findings, its output, and what it does when
//! git fails.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use crate::harness::{
    Repo, command_stem, committed_store, lines, record_text, source_stem, store_with_r,
};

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
fn check_looks_the_base_commit_up_once() {
    let (repo, _) = committed_store();
    repo.write("docs/limits.md", "A batch holds at most 100 jobs.\n");
    repo.commit_all("add a doc");
    let trace = repo.base().join("trace");
    for arguments in [&["check"][..], &["check", "--base", "HEAD~1"]] {
        fs::write(&trace, "").unwrap();
        let run = repo.epistem_with(arguments, &[("GIT_TRACE", trace.to_str().unwrap())]);
        assert_eq!(run.stdout, "0 errors, 0 warnings\n", "{run:?}");
        // The confidence check and the doc check compare with the same commit.
        let looked_up = fs::read_to_string(&trace)
            .unwrap()
            .lines()
            .filter(|line| line.contains("rev-parse --verify"))
            .count();
        assert_eq!(looked_up, 1, "{arguments:?}");
    }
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
