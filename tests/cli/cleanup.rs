//! `epistem stem set`, and the rechecks of `epistem stem refresh` for a file that moved
//! and for a stem that only its writer can read again.

use std::io::Write;
use std::process::{Command, Stdio};

use crate::harness::{Repo, command_stem, judge_again, source_stem};

fn record_stem(id: &str) -> String {
    format!("\n[[stem]]\nprovenance = \"record\"\nid = \"{id}\"\n")
}

/// A `message` stem observed on `observed` that expires on `expires`.
fn message_stem(quote: &str, observed: &str, expires: &str) -> String {
    format!(
        "\n[[stem]]\nprovenance = \"message\"\nwho = \"the owner\"\nwhere = \"chat\"\nquote = \"{quote}\"\nobserved = \"{observed}\"\nexpires = \"{expires}\"\n"
    )
}

#[test]
fn stem_set_changes_fields_where_the_stem_stands() {
    let repo = Repo::new();
    repo.store();
    repo.write("src/limits.py", "MAX_BATCH = 50\n");
    repo.write("src/other.py", "MAX_RETRY = 3\n");
    repo.record(
        "r",
        &format!(
            "{}{}{}",
            command_stem("batch: 50", "2026-12-01"),
            message_stem("Fifty is fine", "2026-11-01", "2026-12-01"),
            source_stem("src/limits.py", "MAX_BATCH = 50")
        ),
    );
    repo.commit_all("add the record");

    // A date is not evidence, so nothing asks for a judgment.
    let dated = repo.ok(&["stem", "set", "r", "2", "expires=2031-11-01"]);
    assert_eq!(
        dated.stdout,
        "set `expires` of stem 2 (message) of epistem/r.md\n"
    );
    let corrected = repo.ok(&[
        "stem",
        "set",
        "r",
        "1",
        "run=paylane limits --all",
        "observed=2026-11-10",
    ]);
    assert_eq!(
        corrected.stdout,
        format!(
            "set `observed` and `run` of stem 1 (command) of epistem/r.md\n{}",
            judge_again("r")
        )
    );
    let record = repo.read("epistem/r.md");
    assert!(
        record.contains("run = \"paylane limits --all\"\noutput = \"batch: 50\"\nobserved = \"2026-11-10\"\nexpires = \"2026-12-01\"\n"),
        "{record}"
    );
    assert!(
        record.contains(
            "quote = \"Fifty is fine\"\nobserved = \"2026-11-01\"\nexpires = \"2031-11-01\"\n"
        ),
        "{record}"
    );
    assert_eq!(record.matches("[[stem]]").count(), 3, "{record}");

    let refusals: [(&[&str], &str); 6] = [
        (&["9", "run=x"], "has no stem 9"),
        (
            &["1", "expirez=2031-01-01"],
            "`expirez` is not a field of a stem",
        ),
        (&["1", "run="], "A field cannot be taken out of a stem"),
        (
            &["3", "lines=1"],
            "`epistem stem refresh r 3 lines=<n>-<m>`",
        ),
        // What `epistem check` would reject is not written.
        (&["2", "expires=2020-01-01"], "[stem-field]"),
        (&["3", "path=src/other.py"], "[source-drift]"),
    ];
    for (arguments, reason) in refusals {
        let refused = repo.epistem(&[&["stem", "set", "r"], arguments].concat());
        assert_eq!(refused.code, 2, "{refused:?}");
        assert!(refused.stderr.contains(reason), "{refused:?}");
    }
    assert_eq!(repo.read("epistem/r.md"), record);
}

/// A committed record `r` whose `source` stem quotes `src/limits.py`, which then moved to
/// `src/config.py`. With `assessed`, the record was judged with `epistem assess` first.
fn store_with_a_moved_file(assessed: bool) -> Repo {
    let repo = Repo::new();
    repo.store();
    repo.write("src/limits.py", "MAX_BATCH = 50\n");
    repo.record("r", &source_stem("src/limits.py", "MAX_BATCH = 50"));
    if assessed {
        repo.ok(&["assess", "r"]);
    }
    repo.commit_all("add the record");
    repo.git(&["mv", "src/limits.py", "src/config.py"]);
    repo
}

#[test]
fn a_refresh_cites_a_file_that_moved_where_it_is_now() {
    for assessed in [true, false] {
        let repo = store_with_a_moved_file(assessed);
        let check = repo.epistem(&["check"]);
        assert_eq!(check.checks(), ["source-drift"], "{check:?}");
        assert!(
            check
                .stdout
                .contains("if the file moved, cite it where it is now with `epistem stem refresh r 1 path=<file>`"),
            "{check:?}"
        );

        let moved = repo.ok(&["stem", "refresh", "r", "path=./src/config.py"]);
        let judged_today = if assessed {
            "`assessed` is now 2026-11-14: the same evidence supports the same confidence\n"
        } else {
            ""
        };
        assert_eq!(
            moved.stdout,
            format!(
                "stem 1 (source): `src/config.py` still matches\n`path` is now `src/config.py`\n{judged_today}"
            )
        );
        let record = repo.read("epistem/r.md");
        assert!(record.contains("path = \"src/config.py\"\n"), "{record}");
        // The evidence is the same in another place, so the judgment is carried over.
        assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
    }
}

#[test]
fn a_refresh_does_not_move_a_stem_to_a_file_without_its_quote() {
    let repo = store_with_a_moved_file(true);
    repo.write("src/other.py", "MAX_RETRY = 3\n");
    repo.git(&["add", "src/other.py"]);
    let before = repo.read("epistem/r.md");

    let wrong = repo.epistem(&["stem", "refresh", "r", "path=src/other.py"]);
    assert_eq!(wrong.code, 1, "{wrong:?}");
    assert!(wrong.stdout.contains("Nothing was changed."), "{wrong:?}");
    let missing = repo.epistem(&["stem", "refresh", "r", "path=src/gone.py"]);
    assert_eq!(missing.code, 2, "{missing:?}");
    assert!(
        missing.stderr.contains("there is no file `src/gone.py`"),
        "{missing:?}"
    );
    assert_eq!(repo.read("epistem/r.md"), before);

    // With `lines=`, the file is quoted where it is now, and the claim is to be read
    // again.
    let quoted = repo.ok(&["stem", "refresh", "r", "path=src/other.py", "lines=1"]);
    assert!(
        quoted.stdout.contains("the quote is replaced"),
        "{quoted:?}"
    );
    assert!(quoted.stdout.ends_with(&judge_again("r")), "{quoted:?}");
    let record = repo.read("epistem/r.md");
    assert!(
        record.contains("path = \"src/other.py\"\nquote = \"MAX_RETRY = 3\"\n"),
        "{record}"
    );
}

#[test]
fn a_stem_that_its_writer_reads_again_is_rechecked_with_what_it_says_now() {
    let repo = Repo::new();
    repo.store();
    repo.record(
        "r",
        &message_stem("Fifty is fine", "2026-10-01", "2026-10-21"),
    );
    repo.commit_all("add the record");
    let expired = repo.ok(&["check"]);
    assert_eq!(expired.checks(), ["stem-expired"]);
    assert!(
        expired
            .stdout
            .contains("`epistem stem refresh r 1 quote=<text>`"),
        "{expired:?}"
    );

    let nothing_given = repo.epistem(&["stem", "refresh", "r", "1"]);
    assert_eq!(nothing_given.code, 2, "{nothing_given:?}");
    assert!(
        nothing_given
            .stderr
            .contains("read it again and give it, as in `epistem stem refresh r 1 quote=<text>`"),
        "{nothing_given:?}"
    );
    let wrong_field = repo.epistem(&["stem", "refresh", "r", "1", "value=50"]);
    assert_eq!(wrong_field.code, 2, "{wrong_field:?}");
    assert!(
        wrong_field
            .stderr
            .contains("`value=` does not recheck stem 1 (message), which takes `quote=`"),
        "{wrong_field:?}"
    );

    // The same words keep the period the stem had, 20 days.
    let confirmed = repo.ok(&["stem", "refresh", "r", "1", "quote=Fifty  is fine"]);
    assert_eq!(
        confirmed.stdout,
        "stem 1 (message): the quote is the same as recorded\n\
         `observed` is now 2026-11-14 and `expires` 2026-12-04\n"
    );
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    let differs = repo.epistem(&["stem", "refresh", "r", "1", "quote=Forty at most"]);
    assert_eq!(differs.code, 1, "{differs:?}");
    assert_eq!(
        differs.stdout,
        "stem 1 (message): the quote differs from the record\n\
         - Fifty is fine\n\
         + Forty at most\n\
         Nothing was changed. Run it again with `--accept` to record this quote.\n"
    );
    let accepted = repo.ok(&[
        "stem",
        "refresh",
        "r",
        "1",
        "quote=Forty at most",
        "--accept",
    ]);
    assert!(accepted.stdout.ends_with(&judge_again("r")), "{accepted:?}");
    assert!(
        repo.read("epistem/r.md")
            .contains("quote = \"Forty at most\"\n")
    );

    // A stem with a number is needed: without one, only a command or source stem is
    // picked.
    let no_number = repo.epistem(&["stem", "refresh", "r", "quote=Forty at most"]);
    assert_eq!(no_number.code, 2, "{no_number:?}");
    assert!(
        no_number.stderr.contains("give the number of the stem"),
        "{no_number:?}"
    );
    let premise = Repo::new();
    premise.store();
    premise.record("a", "");
    premise.record("b", &record_stem("a"));
    let follows = premise.epistem(&["stem", "refresh", "b", "1"]);
    assert_eq!(follows.code, 2, "{follows:?}");
    assert!(
        follows
            .stderr
            .contains("stem 1 (record) follows the record it cites: recheck `a`"),
        "{follows:?}"
    );
}

#[test]
fn a_dry_run_compares_a_stem_and_writes_nothing() {
    let repo = Repo::new();
    repo.store();
    repo.record("r", &command_stem("batch: 100", "2026-11-10"));
    repo.commit_all("add the record");
    let before = repo.read("epistem/r.md");

    let same = repo.epistem_fed(
        &repo.root,
        &["stem", "refresh", "r", "--dry-run"],
        "batch: 100\n",
    );
    assert_eq!(same.code, 0, "{same:?}");
    assert_eq!(
        same.stdout,
        "stem 1 (command): the output is the same as recorded\n\
         Nothing was written: this was a dry run.\n"
    );
    let differs = repo.epistem_fed(
        &repo.root,
        &["stem", "refresh", "r", "--dry-run"],
        "batch: 200\n",
    );
    assert_eq!(differs.code, 1, "{differs:?}");
    assert!(
        differs.stdout.contains("- batch: 100\n+ batch: 200\n"),
        "{differs:?}"
    );
    // The stem stays expired: a dry run does not move its dates.
    assert_eq!(repo.read("epistem/r.md"), before);
    let both = repo.epistem(&["stem", "refresh", "r", "--dry-run", "--accept"]);
    assert_eq!(both.code, 2, "{both:?}");
}

#[test]
fn a_refresh_is_saved_before_its_report_is_printed() {
    let repo = Repo::new();
    repo.store();
    repo.record("r", &command_stem("batch: 100", "2026-12-01"));
    repo.commit_all("add the record");

    // Standard output is a pipe that nothing reads, as after `| head -0`.
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let mut command = Command::new(env!("CARGO_BIN_EXE_epistem"));
    command
        .current_dir(&repo.root)
        .args(["stem", "refresh", "r", "--accept"])
        .stdin(Stdio::piped())
        .stdout(writer)
        .stderr(Stdio::piped());
    repo.isolate(&mut command);
    let mut child = command.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"batch: 200\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("cannot write output"),
        "{output:?}"
    );
    let record = repo.read("epistem/r.md");
    assert!(record.contains("batch: 200\n"), "{record}");
}
