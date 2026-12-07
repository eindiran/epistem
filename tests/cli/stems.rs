//! `epistem stem add` and `epistem stem remove`: what a stem cites and what is
//! refused.

use std::fs;
use std::process::{Command, Stdio};

use crate::harness::{
    Repo, Run, command_stem, judge_again, record_text, source_stem, store_with_r,
};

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
