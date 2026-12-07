+++
id = "annex-auto-init-linux"
topic = "whether git-annex initializes a clone the same way on Linux"
confidence = "medium"
assessed = "2026-12-06"
judged = "360a4dab11630477"
recheck = "On a Linux machine with git-annex 10.20261026 or newer, run the `run` line of the `command` stem in `annex-auto-init`, `annex-auto-init-switches`, and `annex-description-publication`, and compare each with that stem's `output`. Only the first line should differ."

[[stem]]
provenance = "command"
run = "gh run view 47745722778 -R eindiran/epistem --log | grep 'Check the store' | grep -o '[0-9]* errors, [0-9]* warnings'"
output = '''
0 errors, 0 warnings
'''
observed = "2026-12-06"
expires = "2027-01-05"
+++

The triggers and effects recorded in `annex-auto-init` are the same on Linux, which is
where a CI job would run `epistem check` in a fresh clone. They have not been measured
there: every measurement of them was made on macOS.

The check itself runs on Linux. On a GitHub Actions Ubuntu runner with git-annex
10.20261113, `epistem check` passed with no findings in the clone that
`actions/checkout` makes of this repository, whose store has artifacts.

Confidence is medium: the hooks, the filter settings, and the `git-annex` branch are
plain git features with nothing specific to macOS. On Linux only the check was run, and
none of the measurements.
