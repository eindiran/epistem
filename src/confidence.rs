//! The `confidence-unchanged` check: a record whose stems changed while its confidence
//! was not judged again.

use std::collections::BTreeSet;
use std::path::Path;

use crate::error::Error;
use crate::finding::{Check, Finding};
use crate::git;
use crate::layout::STORE_DIR;
use crate::record::{self, Stem};
use crate::state;
use crate::store::RecordFile;

/// The revision that a check compares the store with when the command names none.
pub(crate) const DEFAULT_BASE: &str = "HEAD";

/// Whether two lists of stems hold different evidence. See [`state::evidence`].
fn stems_differ(before: &[Stem], after: &[Stem]) -> bool {
    state::evidence(before) != state::evidence(after)
}

/// Records whose `confidence` was not judged against the stems they have now.
///
/// A record with `judged` is held to it: the digest that `epistem assess` wrote has to
/// match the stems, whatever its dates and the record at `base` say. A date cannot show
/// which stems were judged, since a record can be judged and changed again within one
/// day (`epistem/judged-is-binding.md`). A record without `judged` is compared with
/// `base`: its stems differ while `confidence` and `assessed` are the same. Adding
/// `assessed` to a record that had none is a change.
pub(crate) fn check(
    root: &Path,
    files: &[RecordFile],
    base: Option<&str>,
    staged: bool,
) -> Result<Vec<Finding>, Error> {
    let rev = base.unwrap_or(DEFAULT_BASE);
    let has_base = git::is_commit(root, rev)?;
    if !has_base && base.is_some() {
        return Err(Error::Invalid(format!("`{rev}` does not name a commit")));
    }
    // A repository with no commits has nothing to compare against.
    let changed: BTreeSet<String> = if has_base {
        git::changed_since(root, rev, STORE_DIR, staged)?
            .into_iter()
            .collect()
    } else {
        BTreeSet::new()
    };
    let mut findings = Vec::new();
    for file in files {
        let path = file.rel_path();
        let Some(now) = file.record() else { continue };
        let Some(confidence) = now.confidence else {
            continue;
        };
        let again = format!(
            "judge the confidence against the stems again, then run `epistem assess {}`, with `--confidence <level>` when the value changes",
            file.file_id
        );
        if let Some(judged) = &now.judged {
            if *judged != state::evidence_digest(&now.stems) {
                findings.push(Finding::error(
                    Check::ConfidenceUnchanged,
                    path,
                    format!(
                        "its stems changed after `confidence` (`{confidence}`) was judged, since `judged` does not match them: {again}"
                    ),
                ));
            }
            continue;
        }
        if !changed.contains(&path) {
            continue;
        }
        let Some(before_text) = git::file_at(root, rev, &path)? else {
            continue;
        };
        let Ok(before) = record::parse(&before_text, &file.file_id) else {
            continue;
        };
        if before.record.confidence == Some(confidence)
            && before.record.assessed == now.assessed
            && stems_differ(&before.record.stems, &now.stems)
        {
            findings.push(Finding::error(
                Check::ConfidenceUnchanged,
                path,
                format!(
                    "its stems changed since {rev} while `confidence` (`{confidence}`) and `assessed` did not: {again}"
                ),
            ));
        }
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use jiff::civil::Date;

    use super::*;
    use crate::store::Store;
    use crate::store::testing::record;

    const TODAY: Date = Date::constant(2026, 11, 14);

    /// The text of the record `r` with one `command` stem that printed `output` on the
    /// day `observed`, and with `assessed` when a day is given.
    fn judged_text(output: &str, observed: &str, assessed: Option<&str>) -> String {
        let assessed = assessed.map_or_default(|day| format!("assessed = \"{day}\"\n"));
        format!(
            "+++\nid = \"r\"\ntopic = \"t\"\nconfidence = \"low\"\n{assessed}recheck = \"c\"\n\n[[stem]]\nprovenance = \"command\"\nrun = \"x\"\noutput = \"{output}\"\nobserved = \"{observed}\"\nexpires = \"2026-12-31\"\n+++\n\nA claim.\n"
        )
    }

    /// Commits everything in the repository of `store`.
    fn commit(store: &Store) {
        git::testing::git(store.root(), &["add", "--all"]);
        // Allowed to be empty: an assessment can leave the record as it was.
        git::testing::git(
            store.root(),
            &["commit", "--quiet", "--allow-empty", "--message", "store"],
        );
    }

    /// A repository whose one commit holds `text` as the record `r`.
    fn committed(text: &str) -> (tempfile::TempDir, Store) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        git::testing::git(&root, &["init", "--quiet"]);
        std::fs::create_dir(root.join(STORE_DIR)).unwrap();
        let store = Store::at(root);
        rewrite(&store, text);
        commit(&store);
        (temp, store)
    }

    fn read(store: &Store) -> String {
        std::fs::read_to_string(store.root().join("epistem/r.md")).unwrap()
    }

    /// Replaces the record `r` in the work tree.
    fn rewrite(store: &Store, text: &str) {
        std::fs::write(store.root().join("epistem/r.md"), text).unwrap();
    }

    /// Changes the output that the stem of the record `r` holds, and nothing else.
    fn change_output(store: &Store, from: &str, to: &str) {
        let old = format!("output = \"{from}\"");
        let text = read(store);
        assert!(text.contains(&old), "{text}");
        rewrite(store, &text.replace(&old, &format!("output = \"{to}\"")));
    }

    const NONE: [Check; 0] = [];

    /// Runs `epistem assess r` on the day `today`.
    fn assess_on(store: &Store, today: Date) {
        crate::assess::assess(store, "r", None, today, &mut Vec::new()).unwrap();
    }

    /// The checks of the findings of the confidence check against `HEAD`.
    fn unjudged(store: &Store) -> Vec<Check> {
        let files = store.load().unwrap();
        check(store.root(), &files, None, false)
            .unwrap()
            .iter()
            .map(|finding| finding.check)
            .collect()
    }

    #[test]
    fn stems_changed_and_assessed_again_on_the_same_day_pass() {
        // The commit holds a judgment dated today, written by hand.
        let (_temp, store) = committed(&judged_text("50", "2026-11-14", Some("2026-11-14")));
        change_output(&store, "50", "80");
        assert_eq!(unjudged(&store), [Check::ConfidenceUnchanged]);
        assess_on(&store, TODAY);
        assert_eq!(unjudged(&store), NONE);

        // The commit holds what `assess` wrote today, and the stems change after it.
        commit(&store);
        change_output(&store, "80", "90");
        assert_eq!(unjudged(&store), [Check::ConfidenceUnchanged]);
        assess_on(&store, TODAY);
        assert_eq!(unjudged(&store), NONE);
    }

    #[test]
    fn stems_changed_on_the_same_day_without_a_new_assessment_fail() {
        let (_temp, store) = committed(&judged_text("50", "2026-11-14", Some("2026-11-14")));
        // What `assess` wrote for the stems it judged says nothing about other stems.
        assess_on(&store, TODAY);
        change_output(&store, "50", "80");
        assert_eq!(unjudged(&store), [Check::ConfidenceUnchanged]);
        // The same after a commit, and after an assessment that a change follows.
        commit(&store);
        change_output(&store, "80", "90");
        assert_eq!(unjudged(&store), [Check::ConfidenceUnchanged]);
        assess_on(&store, TODAY);
        change_output(&store, "90", "95");
        assert_eq!(unjudged(&store), [Check::ConfidenceUnchanged]);
    }

    #[test]
    fn a_judgment_that_a_stem_change_follows_fails_whatever_the_commit_holds() {
        // The commit holds no judgment, or one of two weeks ago. After `assess` the date
        // differs from the commit's either way, so the date cannot show the change.
        for base in [None, Some("2026-11-01")] {
            let (_temp, store) = committed(&judged_text("50", "2026-11-01", base));
            assess_on(&store, TODAY);
            assert_eq!(unjudged(&store), NONE, "{base:?}");
            change_output(&store, "50", "80");
            assert_eq!(unjudged(&store), [Check::ConfidenceUnchanged], "{base:?}");
            assess_on(&store, TODAY);
            assert_eq!(unjudged(&store), NONE, "{base:?}");
        }
    }

    #[test]
    fn a_change_of_only_observed_and_expires_is_not_a_change_to_judge() {
        let (_temp, store) = committed(&judged_text("50", "2026-11-01", Some("2026-11-14")));
        let rechecked = judged_text("50", "2026-11-14", Some("2026-11-14"))
            .replace("expires = \"2026-12-31\"", "expires = \"2027-01-31\"");
        rewrite(&store, &rechecked);
        assert_eq!(unjudged(&store), NONE);
        // An assessment before the dates moved still stands after they did.
        rewrite(&store, &judged_text("50", "2026-11-01", Some("2026-11-14")));
        assess_on(&store, TODAY);
        commit(&store);
        let judged = read(&store);
        rewrite(
            &store,
            &judged.replace("observed = \"2026-11-01\"", "observed = \"2026-11-14\""),
        );
        assert_eq!(unjudged(&store), NONE);
    }

    #[test]
    fn a_judgment_on_another_day_passes_and_none_fails_as_before() {
        // The commit holds a judgment of two weeks ago, or none.
        for base in [Some("2026-11-01"), None] {
            let (_temp, store) = committed(&judged_text("50", "2026-11-01", base));
            rewrite(&store, &judged_text("80", "2026-11-01", base));
            assert_eq!(unjudged(&store), [Check::ConfidenceUnchanged], "{base:?}");
            // A later date, written by hand or by `assess`, is a judgment.
            rewrite(&store, &judged_text("80", "2026-11-01", Some("2026-11-14")));
            assert_eq!(unjudged(&store), NONE, "{base:?}");
            rewrite(&store, &judged_text("80", "2026-11-01", base));
            assess_on(&store, TODAY);
            assert_eq!(unjudged(&store), NONE, "{base:?}");
            // So is another confidence.
            let other = judged_text("80", "2026-11-01", base)
                .replace("confidence = \"low\"", "confidence = \"medium\"");
            rewrite(&store, &other);
            assert_eq!(unjudged(&store), NONE, "{base:?}");
        }
    }

    #[test]
    fn reordering_stems_is_not_a_change_and_editing_one_is() {
        let stems = |text: &str| {
            record("r", "t", text, "A claim.")
                .record()
                .unwrap()
                .stems
                .clone()
        };
        let a = "[[stem]]\nprovenance = \"record\"\nid = \"a\"\n";
        let b = "[[stem]]\nprovenance = \"record\"\nid = \"b\"\n";
        assert!(!stems_differ(
            &stems(&format!("{a}{b}")),
            &stems(&format!("{b}{a}"))
        ));
        assert!(stems_differ(&stems(a), &stems(b)));
        assert!(stems_differ(&stems(a), &stems(&format!("{a}{b}"))));
        assert!(stems_differ(&stems(a), &stems("")));
    }

    #[test]
    fn a_stem_that_only_moved_its_dates_holds_the_same_evidence() {
        let stems = |text: &str| {
            record("r", "t", text, "A claim.")
                .record()
                .unwrap()
                .stems
                .clone()
        };
        let command = |output: &str, observed: &str, expires: &str| {
            format!(
                "[[stem]]\nprovenance = \"command\"\nrun = \"r\"\noutput = \"{output}\"\nobserved = \"{observed}\"\nexpires = \"{expires}\"\n"
            )
        };
        let recorded = stems(&command("50", "2026-10-01", "2026-10-31"));
        let rechecked = stems(&command("50", "2026-11-14", "2026-12-14"));
        let changed = stems(&command("80", "2026-11-14", "2026-12-14"));
        assert!(!stems_differ(&recorded, &rechecked));
        assert!(stems_differ(&recorded, &changed));
    }
}
