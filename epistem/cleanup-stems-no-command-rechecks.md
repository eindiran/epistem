+++
id = "cleanup-stems-no-command-rechecks"
topic = "why stem refresh takes a quote again and stem set changes a stem in place"
confidence = "high"
recheck = "Run epistem check in a store whose message stems have expired, and clear one warning with epistem stem refresh or epistem stem set."

[[stem]]
provenance = "measurement"
instrument = "epistem check, in a clone of this repository at commit 74e0d57"
method = "counted the stem-expired warnings by the provenance each names"
value = "45 warnings in 18 records: 27 message stems, 18 command stems"
uncertainty = "none: a count"
samples = 1
by = "agent"
observed = "2026-12-21"

[[stem]]
provenance = "measurement"
instrument = "epistem stem refresh of 0.2.0, in the same clone"
method = "ran the run line of 13 of the 18 expired command stems and piped each to stem refresh; the other 5 need Docker, a full test build, or a network clone"
value = "10 the same as recorded, 2 differ, 1 with no output"
uncertainty = "none: a count"
samples = 13
by = "agent"
observed = "2026-12-21"
+++

In the first cleanup of this repository's store, 27 of its 45 expired stems were message
stems that quote the reports of sessions which had ended. Nothing can be asked of such a
source again, and what it reported cannot change. epistem stem refresh took only command
and source stems, so the one way to clear such a warning was to remove the stem and add
it again with every field typed, which renumbers the stems. A message, post, document,
or measurement stem is therefore rechecked by giving its quote or value again, and
epistem stem set gives a stem that reports a past event a later expires. The other 18
expired stems were command stems: 13 were run again, of which 10 printed the recorded
output, 2 printed other output that left the claim true, and 1 printed nothing because
the file it searches had been split. One of the 2 holds a line of standard error that
its run does not capture, which only epistem stem set can correct without a new stem.

High: counted from epistem check on a clone of this repository at commit 74e0d57 on
2026-12-21, and each rerun was piped to epistem stem refresh there. One store, 37 days
after its first record.
