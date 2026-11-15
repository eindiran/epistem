+++
id = "live-run-recheck-by-rewrite"
topic = "why the block names `epistem stem add` and `epistem stem refresh`"
confidence = "low"
assessed = "2026-11-14"
recheck = "Not a command. Give an agent a stale record with a `command` stem in a repository whose block has the sentence, and see whether it pipes the output to `epistem stem refresh` or edits the file."

[[stem]]
provenance = "document"
title = "epistem documentation/design.md"
revision = "commit 93222dc"
locator = "AGENTS.md block"
quote = "Untested. Added after an agent rechecked a record by rewriting the file, with a paraphrase where the command's output belonged. The tool cannot tell a paraphrase from output, so the block says how output gets recorded."
observed = "2026-11-14"

[[stem]]
provenance = "source"
path = "src/agents_block.md"
quote = '''
Evidence is added with `epistem stem add` and rechecked with `epistem stem refresh`,
which quote a file's lines and take a command's output on standard input, so that what
is recorded is what was printed.
'''
+++

In a live run an agent rechecked a record by rewriting the file, with a paraphrase where the output of the command belonged. `epistem check` cannot tell a paraphrase from output, so the last sentence of the block names the two commands that record what was printed. Whether the sentence changes what agents do is untested.

Low: one run, taken from documentation/design.md before it was shortened.
