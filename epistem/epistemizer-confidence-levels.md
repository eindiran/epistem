+++
id = "epistemizer-confidence-levels"
topic = "how the epistemizer skill sets confidence from the kind of evidence"
confidence = "low"
assessed = "2026-12-07"
judged = "39bb6a6facc1dcb9"
recheck = "Convert a repository with the skill and read the confidence of each record against its stems: epistem list --review, then epistem list --state hypothesis."

[[stem]]
provenance = "message"
who = "the session that converted a Python and Docker repository"
where = "process note 5 of its final report, 2026-11-15"
quote = "The skill names `high` and `low`; a dated first-hand result in the commit that made it is neither, and 15 of 31 records are `medium`."
observed = "2026-11-16"
expires = "2026-12-16"

[[stem]]
provenance = "source"
path = "documentation/design.md"
quote = '''
- `rev` pins a `source` stem to a commit of the repository. `path` is read as that commit
  has it, and without `path` the quote is of the commit's message. The stem has no date
  and cannot go stale (`Proposed`).
'''

[[stem]]
provenance = "source"
path = "src/state.rs"
quote = '''
    if stems.is_empty() {
        let reason = Reason::new("no stems: a hypothesis that has not been checked".to_owned());
'''

[[stem]]
provenance = "record"
id = "live-run-epistemizer-sdr"
+++

The epistemizer skill sets a record's confidence by the kind of evidence: high for what
the agent ran in the session or read in the current code, medium for an account written
when it happened and quoted with rev=, low for a remark or an account without its
conditions, and no stems for a claim that only the old doc asserts. The doc's own
sentence is not quoted with rev= as evidence for that claim, because a rev= stem cannot
go stale and a record with a stem is not listed as a hypothesis.

Low: a default chosen after one conversion, which the owner has not reviewed. The skill
named only high and low then, 15 of the 31 records came out medium, and one of those
rested only on the text of an old doc.
