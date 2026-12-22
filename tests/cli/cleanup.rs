//! The commands that prune a store: `epistem remove`, `rename`, and `merge`,
//! `epistem stem set`, `epistem list --stale`, and the rechecks of `epistem stem refresh`
//! for a file that moved and for a stem that only its writer can read again.

use std::io::Write;
use std::process::{Command, Stdio};

use crate::harness::{Repo, command_stem, judge_again, record_text, source_stem};

fn record_stem(id: &str) -> String {
    format!("\n[[stem]]\nprovenance = \"record\"\nid = \"{id}\"\n")
}

/// A `message` stem observed on `observed` that expires on `expires`.
fn message_stem(quote: &str, observed: &str, expires: &str) -> String {
    format!(
        "\n[[stem]]\nprovenance = \"message\"\nwho = \"the owner\"\nwhere = \"chat\"\nquote = \"{quote}\"\nobserved = \"{observed}\"\nexpires = \"{expires}\"\n"
    )
}

const BLOCK_WRITTEN: &str = "wrote the epistem block to AGENTS.md\n";

#[test]
fn remove_takes_a_record_out_of_the_store_and_the_index() {
    let repo = Repo::new();
    repo.store();
    repo.record("a", "");
    repo.record("b", &record_stem("a"));
    repo.write(
        "epistem/c.md",
        &(record_text("c", "low", "") + "\nIt follows from epistem/a.md.\n"),
    );
    repo.ok(&["index"]);
    repo.write("notes.md", "Intro.\n\nSee epistem/a.md for the limit.\n");
    repo.commit_all("add the records");

    // A record that is a premise stays: the stem that cites it would name nothing.
    let cited = repo.epistem(&["remove", "a"]);
    assert_eq!(cited.code, 2, "{cited:?}");
    assert_eq!(
        cited.stderr,
        "epistem: epistem/a.md was not removed: epistem/b.md in stem 1 (record) cites it. Take each such stem out with `epistem stem remove <id> <n>`, or keep the evidence with `epistem merge a --into <other>`\n"
    );
    assert!(repo.root.join("epistem/a.md").exists());

    repo.ok(&["stem", "remove", "b", "1"]);
    let removed = repo.ok(&["remove", "a"]);
    assert_eq!(
        removed.stdout,
        format!(
            "removed epistem/a.md\n\
             epistem/c.md still points to it: take the pointer out with `epistem revise c`\n\
             notes.md line 3 still names it: take the pointer out\n\
             {BLOCK_WRITTEN}"
        )
    );
    assert!(!repo.root.join("epistem/a.md").exists());
    assert!(!repo.read("AGENTS.md").contains("epistem/a.md"));
    let check = repo.epistem(&["check"]);
    assert!(check.checks().contains(&"dangling-pointer"), "{check:?}");

    let missing = repo.epistem(&["remove", "a"]);
    assert_eq!(missing.code, 2, "{missing:?}");
    assert!(missing.stderr.contains("no record `a`"), "{missing:?}");
    let not_an_id = repo.epistem(&["remove", "../notes"]);
    assert_eq!(not_an_id.code, 2, "{not_an_id:?}");
    assert!(repo.root.join("notes.md").exists());
}

#[test]
fn rename_rewrites_what_names_the_record() {
    let repo = Repo::new();
    repo.store();
    repo.record("a", &command_stem("batch: 100", "2026-12-01"));
    repo.write(
        "epistem/b.md",
        &(record_text("b", "medium", &record_stem("a")) + "\nSee epistem/a.md.\n"),
    );
    repo.ok(&["index"]);
    repo.write(
        "notes.md",
        "See epistem/a.md and [why](epistem/a.md), not `open(\"epistem/a.md\")`.\n\n```text\nepistem/a.md: error\n```\n",
    );
    repo.commit_all("add the records");

    let renamed = repo.ok(&["rename", "a", "batch-size"]);
    assert_eq!(
        renamed.stdout,
        format!(
            "renamed epistem/a.md to epistem/batch-size.md\n\
             epistem/b.md: its `record` stem now cites `batch-size`\n\
             epistem/b.md: its text now points to `batch-size`\n\
             notes.md: 1 pointer now names `batch-size`\n\
             {BLOCK_WRITTEN}"
        )
    );
    assert!(!repo.root.join("epistem/a.md").exists());
    let record = repo.read("epistem/batch-size.md");
    assert!(record.contains("id = \"batch-size\"\n"), "{record}");
    assert!(record.contains("output = \"batch: 100\""), "{record}");
    let citing = repo.read("epistem/b.md");
    assert!(
        citing.contains("provenance = \"record\"\nid = \"batch-size\"\n"),
        "{citing}"
    );
    assert!(citing.contains("See epistem/batch-size.md."), "{citing}");
    // A pointer is rewritten. A name in a string or in a code block is data, and stays.
    assert_eq!(
        repo.read("notes.md"),
        "See epistem/batch-size.md and [why](epistem/batch-size.md), not `open(\"epistem/a.md\")`.\n\n```text\nepistem/a.md: error\n```\n"
    );
    let index = repo.read("AGENTS.md");
    assert!(index.contains("`epistem/batch-size.md`"), "{index}");
    assert!(!index.contains("`epistem/a.md`"), "{index}");
    // The premise of `b` has another name and nothing else changed, so its judgment
    // stands and nothing asks for another.
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    for (new_id, reason) in [
        ("b", "epistem/b.md already exists"),
        ("Not-An-Id", "is not a valid record id"),
        ("batch-size", "has that id already"),
    ] {
        let refused = repo.epistem(&["rename", "batch-size", new_id]);
        assert_eq!(refused.code, 2, "{refused:?}");
        assert!(refused.stderr.contains(reason), "{refused:?}");
    }
    assert!(repo.root.join("epistem/batch-size.md").exists());
}

#[test]
fn merge_moves_the_stems_and_removes_the_record() {
    let repo = Repo::new();
    repo.store();
    repo.write("src/limits.py", "MAX_BATCH = 50\n");
    let source = source_stem("src/limits.py", "MAX_BATCH = 50");
    repo.record(
        "a",
        &format!("{}{source}", command_stem("batch: 50", "2026-12-01")),
    );
    repo.record("b", &format!("{source}{}", record_stem("a")));
    repo.record("c", &format!("{}{}", record_stem("a"), record_stem("b")));
    repo.write("notes.md", "See epistem/a.md.\n");
    repo.commit_all("add the records");

    let merged = repo.ok(&["merge", "a", "--into", "b"]);
    assert_eq!(
        merged.stdout,
        format!(
            "merged epistem/a.md into epistem/b.md: 1 stem moved, 1 stem that it already held left out\n\
             epistem/c.md: its `record` stem now cites `b`\n\
             notes.md: 1 pointer now names `b`\n\
             {BLOCK_WRITTEN}\
             The body of epistem/b.md is as it was. epistem/a.md said:\n\
             \n\
             \x20   The claim of a.\n\
             \x20   \n\
             \x20   The reason for the confidence.\n\
             \n\
             State the one finding with `epistem revise b --claim <claim> --reason <reason>`.\n\
             {}",
            judge_again("b")
        )
    );
    assert!(!repo.root.join("epistem/a.md").exists());
    // The source stem that both held is there once, the command stem came over, and the
    // stem that cited the merged record is gone.
    let target = repo.read("epistem/b.md");
    assert_eq!(target.matches("[[stem]]").count(), 2, "{target}");
    assert!(target.contains("provenance = \"source\""), "{target}");
    assert!(
        target.contains("run = \"paylane limits\"\noutput = \"batch: 50\"\nobserved = \"2026-11-01\"\nexpires = \"2026-12-01\"\n"),
        "{target}"
    );
    assert!(!target.contains("provenance = \"record\""), "{target}");
    // A record that cited both cites the one that is left, once.
    let third = repo.read("epistem/c.md");
    assert_eq!(third.matches("[[stem]]").count(), 1, "{third}");
    assert!(third.contains("id = \"b\"\n"), "{third}");
    assert_eq!(repo.read("notes.md"), "See epistem/b.md.\n");
    assert!(!repo.read("AGENTS.md").contains("`epistem/a.md`"));

    // The merged record has other evidence than was judged, and only that one.
    let check = repo.epistem(&["check"]);
    assert_eq!(check.checks(), ["confidence-unchanged"], "{check:?}");
    assert!(
        check.stdout.starts_with("epistem/b.md: error:"),
        "{check:?}"
    );
    repo.ok(&["assess", "b"]);
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");

    let itself = repo.epistem(&["merge", "b", "--into", "b"]);
    assert_eq!(itself.code, 2, "{itself:?}");
    assert!(
        itself.stderr.contains("cannot be merged into itself"),
        "{itself:?}"
    );
}

#[test]
fn a_merge_that_would_break_the_target_changes_nothing() {
    let repo = Repo::new();
    repo.store();
    // Two records of about 2500 bytes each: together they are over the 4096 of a record.
    let long = |word: &str| command_stem(&word.repeat(450), "2026-12-01");
    repo.record("a", &long("alpha"));
    repo.record("b", &long("bravo"));
    repo.commit_all("add the records");
    let before = repo.read("epistem/b.md");

    let refused = repo.epistem(&["merge", "a", "--into", "b"]);
    assert_eq!(refused.code, 2, "{refused:?}");
    assert!(
        refused.stderr.starts_with(
            "epistem: epistem/a.md was not merged into epistem/b.md. Move only the stems that the one finding needs, as in `epistem merge a --into b --stems <n>,<n>` or `--stems none`, or take stems out of epistem/b.md first:\n"
        ),
        "{refused:?}"
    );
    assert!(refused.stderr.contains("[budget]"), "{refused:?}");
    assert!(repo.root.join("epistem/a.md").exists());
    assert_eq!(repo.read("epistem/b.md"), before);
    assert_eq!(repo.git(&["status", "--porcelain"]), "");

    for (stems, reason) in [
        ("2", "epistem/a.md has no stem 2"),
        ("1,x", "is not `none` or stem numbers joined by commas"),
        ("0", "is not `none` or stem numbers joined by commas"),
    ] {
        let refused = repo.epistem(&["merge", "a", "--into", "b", "--stems", stems]);
        assert_eq!(refused.code, 2, "{refused:?}");
        assert!(refused.stderr.contains(reason), "{refused:?}");
    }
    // With no stem moved, the record that is left holds the evidence it was judged
    // against, and takes the place of the other one.
    repo.write("notes.md", "See epistem/a.md.\n");
    repo.git(&["add", "notes.md"]);
    let replaced = repo.ok(&["merge", "a", "--into", "b", "--stems", "none"]);
    assert!(
        replaced.stdout.starts_with(
            "merged epistem/a.md into epistem/b.md: 0 stems moved, 1 stem not moved\n\
             notes.md: 1 pointer now names `b`\n"
        ),
        "{replaced:?}"
    );
    assert!(
        !replaced.stdout.contains("Judge the confidence"),
        "{replaced:?}"
    );
    assert_eq!(repo.read("epistem/b.md"), before);
    assert!(!repo.root.join("epistem/a.md").exists());
    assert_eq!(repo.ok(&["check"]).stdout, "0 errors, 0 warnings\n");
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

/// The last line of a listing of stale stems.
const STALE_CLOSING: &str = "Read each command line, then run it yourself: epistem runs none of them. A value in angle brackets is for you to fill in. A stem that reports a past event cannot be read again: give it a later date with `epistem stem set <id> <n> expires=<date>`.\n";

#[test]
fn list_stale_gives_the_command_line_that_rechecks_each_stale_stem() {
    let repo = Repo::new();
    repo.store();
    repo.write("src/limits.py", "MAX_BATCH = 50\n");
    let expired = command_stem("batch: 50", "2026-11-10").replace(
        "paylane limits",
        "sh -c 'paylane limits | grep \\\"batch\\\"'",
    );
    repo.record(
        "a",
        &format!(
            "{expired}{}",
            source_stem("src/limits.py", "MAX_BATCH = 40")
        ),
    );
    repo.record(
        "b",
        &format!(
            "{}{}{}",
            message_stem("Fifty is fine", "2026-10-01", "2026-11-01"),
            message_stem("Soon", "2026-11-01", "2026-11-20"),
            command_stem("batch: 50", "2026-12-25")
        ),
    );
    repo.record("c", &source_stem("src/gone.py", "MAX_BATCH = 50"));
    repo.record("d", &record_stem("a"));

    let stale = "a stem 1 (command): expired on 2026-11-10\n\
                 \x20 sh -c 'paylane limits | grep \"batch\"' | epistem stem refresh a 1\n\
                 a stem 2 (source): the quote is not in `src/limits.py`\n\
                 \x20 epistem stem refresh a 2 lines=<n>-<m>\n\
                 b stem 1 (message): expired on 2026-11-01\n\
                 \x20 epistem stem refresh b 1 quote=<what it says now>\n";
    let gone = "c stem 1 (source): `src/gone.py` does not exist\n\
                \x20 epistem stem refresh c 1 path=<where the file is now>\n";
    assert_eq!(
        repo.ok(&["list", "--stale"]).stdout,
        format!("{stale}{gone}{STALE_CLOSING}")
    );
    // A stem that expires within the days given is listed before it does.
    assert_eq!(
        repo.ok(&["list", "--stale", "--within", "7"]).stdout,
        format!(
            "{stale}b stem 2 (message): expires on 2026-11-20\n\
             \x20 epistem stem refresh b 2 quote=<what it says now>\n\
             {gone}{STALE_CLOSING}"
        )
    );

    let fresh = Repo::new();
    fresh.store();
    fresh.record("a", &command_stem("batch: 50", "2026-12-25"));
    assert_eq!(fresh.ok(&["list", "--stale"]).stdout, "");
    // A stem with no `expires` is listed only when asked for. One that a file is
    // compared with is not: the check reports it when it changes.
    fresh.write("src/limits.py", "MAX_BATCH = 50\n");
    fresh.record(
        "b",
        &format!(
            "\n[[stem]]\nprovenance = \"document\"\ntitle = \"Manual\"\nrevision = \"rev 2\"\nlocator = \"page 3\"\nquote = \"At most 50.\"\nobserved = \"2026-11-01\"\n{}",
            source_stem("src/limits.py", "MAX_BATCH = 50")
        ),
    );
    assert_eq!(fresh.ok(&["list", "--stale"]).stdout, "");
    assert_eq!(
        fresh.ok(&["list", "--stale", "--undated"]).stdout,
        format!(
            "b stem 1 (document): observed on 2026-11-01, and never expires\n\
             \x20 epistem stem refresh b 1 quote=<what it says now>\n\
             {STALE_CLOSING}"
        )
    );
    let without_stale = fresh.epistem(&["list", "--within", "7"]);
    assert_eq!(without_stale.code, 2, "{without_stale:?}");
}

#[test]
fn list_stale_pipes_the_output_of_every_part_of_a_command() {
    for (run, printed) in [
        ("echo one; echo two", "( echo one; echo two )"),
        ("cd src && make limits", "( cd src && make limits )"),
        ("make limits || true", "( make limits || true )"),
        ("make serve & wait", "( make serve & wait )"),
        // One pipeline needs no subshell, and neither does a redirection.
        ("make limits 2>&1 | sort", "make limits 2>&1 | sort"),
    ] {
        let repo = Repo::new();
        repo.store();
        repo.record(
            "a",
            &command_stem("batch: 50", "2026-11-10").replace("paylane limits", run),
        );
        assert_eq!(
            repo.ok(&["list", "--stale"]).stdout,
            format!(
                "a stem 1 (command): expired on 2026-11-10\n\
                 \x20 {printed} | epistem stem refresh a 1\n{STALE_CLOSING}"
            )
        );
    }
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
