+++
id = "annex-auto-init-switches"
topic = "stopping git-annex from initializing a clone"
confidence = "high"
recheck = "In a fresh clone of a store with an annexed artifact, create `.noannex` or set `annex.pre-init-command` to `false`, run `epistem check`, and print its exit code."

[[stem]]
provenance = "command"
run = '''
In a fresh clone of a store with one annexed artifact:
  touch .noannex; epistem check; echo $?; git config --get annex.uuid
In another fresh clone:
  git config annex.pre-init-command false; epistem check; echo $?; git config --get annex.uuid
'''
output = '''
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

Confidence is high: both switches were measured with git-annex 10.20261113 on macOS, in
fresh clones, on the day recorded. The first line of each pair in the output is the
script's summary and the second is what `epistem check` printed.
