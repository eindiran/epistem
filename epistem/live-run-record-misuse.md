+++
id = "live-run-record-misuse"
topic = "why the help states one claim per record and an exact `run`"
confidence = "low"
assessed = "2026-11-14"
recheck = "Not a command. Give an agent a task with two unrelated findings and a long command to record, and read the records it writes."

[[stem]]
provenance = "document"
title = "epistem documentation/design.md"
revision = "commit 93222dc"
locator = "CLI, the commands that write a record"
quote = "Two rules are stated in the help that an agent reads before it writes, and no check enforces them. The help of `epistem new` and of `--claim` says that a record states one claim. The help of `epistem stem add` says that `run` is the exact command line, not shortened and not described, and that a command too long for one line goes in a committed script. In a live run an agent put two findings in one record and wrote a `run` with an ellipsis in it."
observed = "2026-11-14"

[[stem]]
provenance = "source"
path = "src/cli.rs"
quote = '''
    /// A record states one claim. A second finding gets a second record, with its own
    /// evidence, confidence, and recheck.
'''

[[stem]]
provenance = "source"
path = "src/cli.rs"
quote = '''
    /// `run` is the exact command line that printed the output, written so that it can
    /// be run again: nothing shortened, and no description in its place. A command too
    /// long for one line goes in a committed script, and `run` is the command that runs
    /// the script.
'''
+++

In a live run an agent using epistem put two findings into one record and wrote a `run` field with an ellipsis in it. The help of `epistem new`, of `--claim`, and of `epistem stem add` states both rules for that reason. No check enforces either.

Low: one run, taken from documentation/design.md before it was shortened. The transcript is not in the repository.
