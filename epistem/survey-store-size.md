+++
id = "survey-store-size"
topic = "why the store has a size budget"
confidence = "medium"
assessed = "2026-11-15"
judged = "07a814295023d430"
recheck = 'Read sections 1.4 and "The hunch, part by part" of research/prior-art.md in the agent-docs repository.'

[[stem]]
provenance = "document"
title = "agent-docs research/prior-art.md"
revision = "sha256 7b4ee4e7cb87 (untracked working copy, 2026-11-14)"
locator = "The hunch, part by part"
quote = "| Make it exhaustive | Contradicted | Every measured high-volume configuration did worse (1.4, bucket 3). Detail per entry is supported (1.7). Number of entries is not |"
observed = "2026-11-14"
artifact = ".artifacts/survey-store-size/agent-docs-prior-art.md"
key = "SHA256E-s24141--7b4ee4e7cb879f2bd5e0f12f7dc3b1829d6fc2ff2e6d20ee0b81930caf40124f.md"

[[stem]]
provenance = "source"
path = "src/budget.rs"
quote = '''
/// Lines of the epistem block in `AGENTS.md`, markers included, past which the check
/// warns. `index_lines` under `[budget]` in `epistem/config.toml` replaces it. Not
/// measured: epistem/index-size-limit.md
pub(crate) const DEFAULT_MAX_INDEX_LINES: usize = 250;
'''
+++

In the prior-art survey, every measured configuration with a high volume of notes or a
large always-loaded context did worse than a small curated one. The store's limits are
there for that reason, and they bound what is always loaded: the size of each record
and topic, and the line count of the index block. The number of records is not limited.
The numbers are placeholders that no measurement set.

Medium: a literature survey whose comparisons confound volume with other differences.
