+++
id = "annex-auto-init-switches"
topic = "stopping git-annex from initializing a clone"
confidence = "high"
recheck = "From the repository root, run the `run` line of the `command` stem and compare what it prints with `output`."

[[stem]]
provenance = "command"
run = "cargo build --quiet && scripts/measure-annex-init.sh switches target/debug/epistem"
output = '''
git-annex 10.20261113, Darwin
.noannex: epistem check exit 2; annex.uuid unset
epistem: `git annex whereis --json --json-error-messages -- epistem/.artifacts` failed: Initialization prevented by .noannex file (remove the file to override)
annex.pre-init-command=false: epistem check exit 2; annex.uuid unset
epistem: `git annex whereis --json --json-error-messages -- epistem/.artifacts` failed: Initialization prevented by git configured command 'false'
'''
observed = "2026-11-14"
expires = "2027-05-14"

[[stem]]
provenance = "record"
id = "annex-auto-init"
+++

A `.noannex` file at the top of a clone, or `annex.pre-init-command` set to a command
that fails, stops git-annex from initializing that clone by itself. `epistem check` then
exits 2 in a clone whose store has an annexed artifact, because `git annex whereis`
cannot run. epistem applies neither switch.

Confidence is high: `scripts/measure-annex-init.sh` measured both switches in fresh
clones on the day recorded, with git-annex 10.20261113 on macOS. For each switch the
output has the script's summary, then the first line `epistem check` printed on standard
error.
