+++
id = "annex-auto-init-linux"
topic = "whether git-annex initializes a clone the same way on Linux"
confidence = "medium"
recheck = "On a Linux machine with git-annex 10.20261026 or newer, run the `run` line of the `command` stem in `annex-auto-init`, `annex-auto-init-switches`, and `annex-description-publication`, and compare each with that stem's `output`. Only the first line should differ."
+++

The triggers and effects recorded in `annex-auto-init` are the same on Linux, which is
where a CI job would run `epistem check` in a fresh clone. This has not been checked:
every measurement so far was made on macOS.

Confidence is medium: the hooks, the filter settings, and the `git-annex` branch are
plain git features with nothing specific to macOS, and nothing was run on Linux.
