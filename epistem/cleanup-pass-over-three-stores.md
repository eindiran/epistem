+++
id = "cleanup-pass-over-three-stores"
topic = "what a cleanup pass found in three stores, and what reading one cost"
confidence = "medium"
recheck = "Run the epistem-cleanup skill on a store of more than fifty records, and count its verdicts and the tokens of its subagents."

[[stem]]
provenance = "measurement"
instrument = "five read-only subagents on clones of two private stores, each given the verdict table of the epistem-cleanup skill"
method = "summed the verdict tables of their reports, one row per record, and read the token count and duration the harness gave for each"
value = "188 records: 145 keep, 13 merge, 12 condense, 9 correct, 7 remove, 2 superseded. 40 records: 31 keep, 5 move, 2 condense, 1 correct, 1 remove. Tokens per subagent: 287k, 297k, 344k, 312k for 47 records each, 267k for 40. Duration: 700 to 995 s"
uncertainty = "the verdicts are one reader's judgment per record"
samples = 228
by = "agent"
observed = "2026-12-21"
+++

A cleanup keeps most records and finds its work in a few kinds. In a private store of
188 records, four weeks old, four subagents that each read 47 records gave 145 keep, 13
merge, 12 condense, 9 correct, 7 remove, and 2 superseded. In a private global store of
40 records, 17 days old, one subagent gave 31 keep, 5 move to a project's store, 2
condense, 1 correct, and 1 remove, and reran 41 of its 49 command stems: 36 printed the
recorded output. The corrections were claims that a later change had made false while
their evidence still passed epistem check: a move that had since happened, a count the
code had changed, two records that contradict each other. Each subagent took 12 to 17
minutes and 270,000 to 345,000 tokens for its records, so a store of 188 cost about 1.2
million tokens to read. The subagents changed nothing, and no recheck reached a host or
a device, so each verdict is a reading of the record against its repository.

Medium: one pass per store on 2026-12-21, by subagents of one model, and the verdicts
were not all checked by a second reader. The counts are from their reports and the token
counts from the harness.
