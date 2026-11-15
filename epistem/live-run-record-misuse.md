+++
id = "live-run-record-misuse"
topic = "why the help states one claim per record and an exact `run`"
confidence = "low"
assessed = "2026-11-15"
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
    /// be run again: nothing shortened, and no description in its place. One command
    /// line can be as long as it has to be. A procedure of several commands goes in a
    /// committed script, and `run` is the command that runs the script.
'''

[[stem]]
provenance = "message"
who = "coding agents that tested epistem in two other repositories"
where = "their reports, relayed in the task that asked for the change"
quote = "\"A command too long for one line goes in a committed script\" left sessions unsure about 130- and 330-character one-liners; a script would also fall under the repository's linters."
observed = "2026-11-15"
expires = "2027-05-15"
+++

In a live run an agent using epistem put two findings into one record and wrote a `run`
field with an ellipsis in it. The help of `epistem new`, of `--claim`, and of
`epistem stem add` states both rules for that reason. No check enforces either. The help
of `stem add` first sent a command too long for one line to a script. Agents then could
not tell whether a line of 130 or 330 characters was too long, so it now says that one
command line can be as long as it has to be and that a procedure of several commands
goes in a script.

Low: one run for the two rules, taken from documentation/design.md before it was
shortened, and one relayed report for the length. No transcript is in the repository.
