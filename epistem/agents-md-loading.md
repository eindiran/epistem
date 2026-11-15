+++
id = "agents-md-loading"
topic = "which layouts make Claude Code load AGENTS.md"
confidence = "medium"
assessed = "2026-11-14"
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
+++

Claude Code does not load a bare `AGENTS.md` in every layout: 2.1.269 loaded it in none of the layouts tried, and 2.1.321 not when a `CLAUDE.md` is beside it or in the parent directory. Both versions load it when a `CLAUDE.md` imports it with `@AGENTS.md`.

Medium: one run per cell on 2026-11-13, two versions, and a user-level `CLAUDE.md` was not tested. Other harnesses are untested.
