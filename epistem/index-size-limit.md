+++
id = "index-size-limit"
topic = "whether 250 lines is a good limit for the epistem block in AGENTS.md"
confidence = "low"
assessed = "2026-11-15"
judged = "ade55a3eeac2a126"
recheck = "Run the agent-docs eval with blocks of about 50, 250, and 500 lines, and compare how often agents open the record a task needs and how often they write a record."

[[stem]]
provenance = "record"
id = "eval-index-grouping"
+++

An epistem block of up to 250 lines, markers included, is short enough that agents
still find and open the record a task needs, and the check warns past it
(DEFAULT_MAX_INDEX_LINES in src/budget.rs). The user chose the number as a default to
evaluate over time. One eval has tested it: with indexes of about 215 and 245 lines,
agents opened the note their task needed in every run.

Low: that eval's tasks named their note's topic in their own words, so finding it was
easy at every length. A longer index, or a target that is harder to recognize, is
untested. A repository can set another limit in epistem/config.toml.
