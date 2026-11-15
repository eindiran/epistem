+++
id = "live-run-store-size"
topic = "how many records a first pass over a repository's docs produced"
confidence = "high"
assessed = "2026-11-15"
judged = "269839e81ece7feb"
recheck = "Count the records in each store after its first pass."

[[stem]]
provenance = "message"
who = "the session that cut epistem's own docs and moved their findings into records"
where = "its report to the coordinating session, 2026-11-14"
quote = "| Records | 4 | 25 |"
observed = "2026-11-15"
expires = "2027-11-15"

[[stem]]
provenance = "message"
who = "the session that set up an epistem store in a firmware and hardware repository"
where = "its second report to the coordinating session, 2026-11-15"
quote = "Two new records hold the BOM's example parts: `supply-rating` and `motor-rating`. The store has 35 records."
observed = "2026-11-15"
expires = "2027-11-15"

[[stem]]
provenance = "source"
path = "src/budget.rs"
quote = '''
/// Lines of the epistem block in `AGENTS.md`, markers included, past which the check
/// warns. `index_lines` under `[budget]` in `epistem/config.toml` replaces it. Not
/// measured: epistem/index-size-limit.md
pub(crate) const DEFAULT_MAX_INDEX_LINES: usize = 250;
'''

[[stem]]
provenance = "record"
id = "survey-store-size"
+++

One session's pass over a repository's docs and comments filled most of the 40-record
budget that the store then had: 25 records in this repository, and 33 in a firmware and
hardware repository, which reached 35 after its stored documents were added. Neither
pass recorded every finding: survey tables, scaffold text, and one-line comments about
tool behavior were left where they were. The record count limit was removed for this
reason, and the check warns about the length of the index block instead.

High for the counts, which each session reported from its store.
