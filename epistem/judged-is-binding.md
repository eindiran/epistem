+++
id = "judged-is-binding"
topic = "why a record's judged digest is checked whatever its assessed date says"
confidence = "high"
assessed = "2026-12-21"
judged = "50b612ebf4c07a92"
recheck = "Run cargo test --lib a_judgment_that_a_stem_change and cargo test --test cli a_recheck_of_one_stem. Both fail when the digest only excuses a record."

[[stem]]
provenance = "source"
path = "src/confidence.rs"
quote = '''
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
'''

[[stem]]
provenance = "source"
path = "src/confidence.rs"
quote = '''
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
'''

[[stem]]
provenance = "source"
path = "src/stem/refresh.rs"
quote = '''
    // The same evidence supports the same judgment, when the judgment was of these stems.
    // After another stem changed, the writer has to judge again, and a new date would
    // hide that.
    let covers = confirmed && judgment_covers(store, id, record)?;
    let reassessed = covers && record.assessed.is_some();
'''
+++

A record with judged fails confidence-unchanged whenever the digest does not match its
stems, and a recheck that confirms one stem moves assessed only when the judgment covers
the stems. In 0.1.0 the digest could only excuse a record: the check compared assessed
with the record at the base, so a record passed after epistem assess followed by another
stem add, because assessed then differed from the base's. A stem refresh that confirmed
one stem also wrote today's date into assessed beside a stem that was never judged,
which cleared confidence-outdated. Both were run in a scratch repository on 2026-12-06,
on macOS and on Linux, and each is a test now.

High: both passes were reproduced with the 0.1.0 code before the change, and the cases
are the tests quoted here.
