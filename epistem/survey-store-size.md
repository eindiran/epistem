+++
id = "survey-store-size"
topic = "why the store has a size budget"
confidence = "medium"
assessed = "2026-11-14"
recheck = 'Read sections 1.4 and "The hunch, part by part" of research/prior-art.md in the agent-docs repository.'

[[stem]]
provenance = "document"
title = "agent-docs research/prior-art.md"
revision = "sha256 7b4ee4e7cb87 (untracked working copy, 2026-11-14)"
locator = "The hunch, part by part"
quote = "| Make it exhaustive | Contradicted | Every measured high-volume configuration did worse (1.4, bucket 3). Detail per entry is supported (1.7). Number of entries is not |"
observed = "2026-11-14"

[[stem]]
provenance = "source"
path = "src/budget.rs"
quote = '''
pub(crate) const MAX_RECORDS: usize = 40;
pub(crate) const MAX_RECORD_BYTES: usize = 4096;
'''
+++

In the prior-art survey, every measured configuration with a high volume of notes or a large always-loaded context did worse than a small curated one. The store has a budget for that reason. Its numbers are placeholders that no measurement set.

Medium: a literature survey whose comparisons confound volume with other differences.
