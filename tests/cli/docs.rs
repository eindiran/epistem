//! The checks of files outside the store: the line limits of docs and pointers to
//! records.

use crate::harness::{GREP_CONFIG, lines, store_with_r};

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
