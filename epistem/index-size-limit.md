+++
id = "index-size-limit"
topic = "whether 250 lines is a good limit for the epistem block in AGENTS.md"
confidence = "low"
recheck = "Run the agent-docs eval with blocks of about 50, 250, and 500 lines, and compare how often agents open the record a task needs and how often they write a record."
+++

An epistem block of up to 250 lines, markers included, is short enough that agents still
find and open the record a task needs, and the check warns past it
(DEFAULT_MAX_INDEX_LINES in src/budget.rs). The number was chosen by the user as a
default to evaluate over time, not measured.

Low: a hypothesis. No eval has run with a block longer than about 40 lines. A repository
can set another limit in epistem/config.toml.
