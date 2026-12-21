+++
id = "check-duration"
topic = "how long epistem check takes"
confidence = "high"
assessed = "2026-12-21"
judged = "3d6a3b908ceb9332"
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

[[stem]]
provenance = "measurement"
instrument = "hyperfine 1.19.0 on an Apple M4 Pro, macOS 15.8.1"
method = "`hyperfine --warmup 3 --runs 20 'epistem check'` at the root of this repository, with epistem 0.2.0 from crates.io, 67 records, and 3 artifacts, so that git-annex runs"
value = "290.6 ms mean"
uncertainty = "standard deviation 3.3 ms, range 283.7 to 300.4 ms"
samples = 20
by = "agent"
observed = "2026-12-21"

[[stem]]
provenance = "measurement"
instrument = "hyperfine 1.19.0 on an Apple M4 Pro, macOS 15.8.1"
method = "`hyperfine --warmup 3 --runs 20 'epistem check'` at the root of a clone of a private repository, with epistem 0.2.0 from crates.io, 188 records, and no artifacts"
value = "153.6 ms mean"
uncertainty = "standard deviation 1.4 ms, range 151.8 to 156.6 ms"
samples = 20
by = "agent"
observed = "2026-12-21"
+++

epistem check takes a fraction of a second on the stores measured, so a hook can run it
at the end of every agent turn: about 30 ms with 0.1.0 on a store of four records
without artifacts, and with 0.2.0 about 0.15 s on a store of 188 records without
artifacts and about 0.3 s on this repository's store of 67 records, where three
artifacts make it run git-annex.

High for this machine and these stores. documentation/hooks.md at commit 93222dc said
0.1 to 0.2 s and did not say how that was measured. How much of the 0.3 s is git-annex
was not measured.
