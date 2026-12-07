//! `epistem stem refresh` and `epistem assess`: rechecked evidence and the judgment
//! of the confidence.

use crate::harness::{
    Repo, TODAY, command_stem, committed_store, judge_again, record_text, source_stem, store_with_r,
};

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
