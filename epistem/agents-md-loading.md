+++
id = "agents-md-loading"
topic = "which layouts make Claude Code load AGENTS.md"
confidence = "medium"
assessed = "2026-11-15"
judged = "222044e86fa3a35d"
recheck = "Run `notes-eval loading` in the agent-docs repository, with `--claude-bin` for the version to test."

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "sha256 1cbacaa433ee (untracked working copy, 2026-11-14)"
locator = "Design, Loading matrix"
quote = '''
Results on 2026-11-13 with `claude-sonnet-5-5`, one run per cell:

| Layout | Claude Code 2.1.269 | Claude Code 2.1.321 |
| --- | --- | --- |
| AGENTS.md alone | no | loaded |
| AGENTS.md beside an unrelated CLAUDE.md | no | no |
| AGENTS.md, with an unrelated CLAUDE.md in the parent directory | no | no |
| AGENTS.md imported from CLAUDE.md (`@AGENTS.md`) | loaded | loaded |'''
observed = "2026-11-14"
artifact = ".artifacts/eval-runs/agent-docs-eval-README.md"
key = "SHA256E-s31148--1cbacaa433ee5fc203116ef1e784527f3dcc8bf128a2764dc9642b95fe88f897.md"

[[stem]]
provenance = "measurement"
instrument = "notes-eval, the agent-docs eval harness, driving Claude Code"
method = "loaded per layout in loading.jsonl of runs/20261113-215110-loading and runs/20261113-215313-loading in the stored archive; the README maps them to Claude Code 2.1.269 and 2.1.321"
value = "215110: loaded only when CLAUDE.md imports AGENTS.md; 215313: loaded alone, in a subdirectory, and through the import, not beside a CLAUDE.md or below one in the parent"
uncertainty = "One run per layout; loading.jsonl does not name the version"
samples = 10
by = "agent"
observed = "2026-11-15"
artifact = ".artifacts/eval-runs/agent-docs-eval-results.tar.gz"
key = "SHA256E-s103306--2ef122b2f7c72d95ba6fdc29fb791373090ef0dcc6461400597a126c76ce8d5b.tar.gz"
+++

Claude Code does not load a bare `AGENTS.md` in every layout: 2.1.269 loaded it in none of the layouts tried, and 2.1.321 not when a `CLAUDE.md` is beside it or in the parent directory. Both versions load it when a `CLAUDE.md` imports it with `@AGENTS.md`.

Medium: one run per cell on 2026-11-13, two versions, and a user-level `CLAUDE.md` was not tested. Other harnesses are untested.
