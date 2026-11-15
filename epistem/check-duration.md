+++
id = "check-duration"
topic = "how long epistem check takes"
confidence = "high"
assessed = "2026-11-14"
recheck = "Run `hyperfine --warmup 3 --runs 20 'epistem check'` at the root of this repository."

[[stem]]
provenance = "measurement"
instrument = "hyperfine 1.19.0 on an Apple M4 Pro, macOS (Darwin 24.6.0)"
method = "`hyperfine --warmup 3 --runs 20 'epistem check'` at the root of this repository, with epistem 0.1.0 built by `cargo install` from commit 93222dc, 4 records, and no artifacts"
value = "28.3 ms mean"
uncertainty = "standard deviation 0.6 ms, range 27.2 to 29.9 ms"
samples = 20
by = "agent"
observed = "2026-11-14"
+++

`epistem check` takes about 30 ms on a store of four records without artifacts, so a hook can run it at the end of every agent turn.

High for this machine and store. documentation/hooks.md at commit 93222dc said 0.1 to 0.2 s and did not say how that was measured. A store with artifacts also runs git-annex, which was not timed.
