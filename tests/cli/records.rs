//! `epistem new`, `revise`, `list`, `show`, and `index`: records, the block that lists
//! them, and what a write does to the files.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::harness::{
    ARTIFACT, ARTIFACT_PATH, GREP_CONFIG, Repo, annexed_store_with_r, artifact_stem, command_stem,
    judge_again, record_text, source_stem, store_with_r,
};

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

#[test]
fn the_review_takes_for_a_pointer_what_the_check_takes_for_one() {
    let repo = Repo::new();
    repo.store();
    repo.write("src/limits.py", "MAX_BATCH = 50\n");
    // A name in prose or a comment points to a record. The same text after a quote
    // mark, as the end of a longer path, or in a code block of a doc is data.
    repo.write(
        "src/worker.py",
        "# The limit: epistem/in-a-comment.md\nopen(\"epistem/in-a-string.md\")\n",
    );
    repo.write(
        "docs/limits.md",
        "See epistem/in-prose.md and vendor/epistem/in-a-longer-path.md.\n\n```text\nepistem/in-a-code-block.md: error\n```\n",
    );
    repo.git(&["add", "src", "docs"]);
    let ids = [
        "in-a-code-block",
        "in-a-comment",
        "in-a-longer-path",
        "in-a-string",
        "in-prose",
    ];
    for id in ids {
        repo.record(id, &source_stem("src/limits.py", "MAX_BATCH = 50"));
    }
    // A record that another one names in its text.
    repo.write(
        "epistem/in-a-record.md",
        &record_text("in-a-record", "medium", "").replace(
            "The claim of in-a-record.",
            "It follows from epistem/in-prose.md.",
        ),
    );
    repo.ok(&["index"]);

    let review = repo.ok(&["list", "--review"]).stdout;
    let unnamed: Vec<&str> = review
        .lines()
        .filter_map(|line| line.strip_prefix("  - nothing names `epistem/"))
        .filter_map(|rest| rest.split_once(".md`").map(|(id, _)| id))
        .collect();
    assert_eq!(
        unnamed,
        [
            "in-a-code-block",
            "in-a-longer-path",
            "in-a-record",
            "in-a-string"
        ],
        "{review}"
    );

    // With the records gone, the check reports the same two names as pointers.
    for id in ids {
        fs::remove_file(repo.root.join(format!("epistem/{id}.md"))).unwrap();
    }
    repo.ok(&["index"]);
    let dangling: Vec<String> = repo
        .ok(&["check"])
        .stdout
        .lines()
        .filter(|line| line.ends_with("[dangling-pointer]"))
        .map(|line| line.split(": warning: ").next().unwrap().to_owned())
        .collect();
    assert_eq!(dangling, ["docs/limits.md", "src/worker.py"]);
}

#[test]
fn the_review_gives_the_reason_and_leaves_what_to_do_to_show() {
    let repo = Repo::new();
    repo.store();
    repo.write("src/limits.py", "MAX_BATCH = 80\nRETRY = 3\n");
    repo.write("data/table.bin", "second");
    repo.git(&["add", "src", "data"]);
    // `printf first | shasum -a 256`: the file held `first` when the stem was written.
    let digest = "a7937b64b8caa58f03721bb6bacf5c78cb235febe0e70b1b84cd99541461a08e";
    let source = |fields: &str| format!("\n[[stem]]\nprovenance = \"source\"\n{fields}\n");
    // One record for each way a stem goes stale, each with its own way to put it right.
    repo.record(
        "absent",
        &source("path = \"src/limits.py\"\nabsent = \"RETRY\""),
    );
    repo.record(
        "digest",
        &source(&format!("path = \"data/table.bin\"\nsha256 = \"{digest}\"")),
    );
    repo.record("expired", &command_stem("batch: 100", "2026-11-10"));
    repo.record("moved", &source_stem("src/gone.py", "MAX_BATCH = 50"));
    repo.record("quote", &source_stem("src/limits.py", "MAX_BATCH = 50"));
    // Named by a doc, so that the stale stem is each record's only reason.
    repo.write(
        "docs/limits.md",
        "See epistem/absent.md, epistem/digest.md, epistem/expired.md, epistem/moved.md, and\nepistem/quote.md.\n",
    );
    repo.git(&["add", "docs"]);

    let second = "16367aacb67a4a017c8da8ab95682ccb390863780f7114dda0a0e0c55644c7c4";
    let stale = [
        (
            "absent",
            "stem 1 (source): the `absent` text is in `src/limits.py`".to_owned(),
            ": read the claim again and correct the record",
        ),
        (
            "digest",
            format!("stem 1 (source): the SHA-256 of `data/table.bin` is now {second}"),
            ": record the new digest with `epistem stem refresh digest 1 --accept`",
        ),
        (
            "expired",
            "stem 1 (command): expired on 2026-11-10".to_owned(),
            ": run the command again and pipe its output to `epistem stem refresh expired 1`",
        ),
        (
            "moved",
            "stem 1 (source): `src/gone.py` does not exist".to_owned(),
            ": if the file moved, add a stem that cites it where it is now, then remove this one with `epistem stem remove moved 1`",
        ),
        (
            "quote",
            "stem 1 (source): the quote is not in `src/limits.py`".to_owned(),
            ": quote the file again with `epistem stem refresh quote 1 lines=<n>-<m>`",
        ),
    ];
    let listed: Vec<String> = stale
        .iter()
        .map(|(id, reason, _)| {
            format!("{id}  [needs-recheck]  medium  topic of {id}\n  - needs a recheck: {reason}\n")
        })
        .collect();
    assert_eq!(
        repo.ok(&["list", "--review"]).stdout,
        format!(
            "{}Each line is a reason to read the record again, not a verdict. Delete or merge a record only after reading it.\n",
            listed.concat()
        )
    );
    for (id, reason, what_to_do) in &stale {
        let shown = repo.ok(&["show", id]).stdout;
        let line = format!("- {reason}{what_to_do}");
        assert_eq!(shown.lines().nth(1), Some(line.as_str()), "{id}");
    }
}

#[test]
fn a_field_that_a_command_adds_goes_where_the_format_has_it() {
    let repo = Repo::new();
    repo.store();
    // Written by hand with two of its fields left out.
    repo.write(
        "epistem/r.md",
        "+++\nid = \"r\"\ntopic = \"a topic\"\n+++\n\nA claim.\n",
    );
    repo.ok(&["index"]);

    repo.ok(&["revise", "r", "--recheck", "Run the recheck."]);
    assert_eq!(
        repo.read("epistem/r.md"),
        "+++\nid = \"r\"\ntopic = \"a topic\"\nrecheck = \"Run the recheck.\"\n+++\n\nA claim.\n"
    );
    repo.ok(&["assess", "r", "--confidence", "low"]);
    let record = repo.read("epistem/r.md");
    let fields: Vec<&str> = record
        .lines()
        .filter_map(|line| line.split_once(" = ").map(|(name, _)| name))
        .collect();
    assert_eq!(
        fields,
        ["id", "topic", "confidence", "assessed", "judged", "recheck"],
        "{record}"
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
}
