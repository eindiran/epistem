+++
id = "cleanup-review-signals-tried"
topic = "why list --review names records that read alike, and a signal that was dropped"
confidence = "medium"
recheck = "Run epistem list --review in a store after a cleanup pass has given its verdicts, and count the merged pairs among the pairs it names as reading alike. For the dropped signal, look up the file paths each body names with git ls-files."

[[stem]]
provenance = "measurement"
instrument = "epistem list --review of this change, and a script that checks a path pattern against git ls-files, on clones of three stores"
method = "compared the pairs that the review names as reading alike in the largest store with the pairs its cleanup verdicts name, and counted the records whose body or recheck names a path that is not tracked, reading each hit"
value = "alike: 44 pairs named, 8 of 15 proposed merges and replacements among them. Untracked paths: 10 of 62, 24 of 188, 2 of 28 records, none of them a file that left the repository"
uncertainty = "one pass of verdicts as the reference"
samples = 3
by = "agent"
observed = "2026-12-21"

[[stem]]
provenance = "source"
path = "src/review.rs"
quote = "const ALIKE: f64 = 0.35;"
+++

epistem list --review names the records whose topic and claim read like another
record's: the cosine of their word counts, each word weighted down by the number of
records that use it, is at least 0.35. In a private store of 188 records that named 44
of 17,578 pairs, and 8 of the 15 merges and replacements that a cleanup of the store
proposed were among them. It missed two records that contradict each other and a group
of three from one investigation. The other pairs it names are records of one subject,
which a cleanup reads together anyway. A second signal was tried and not built: a record
whose body names a file the repository does not have. It matched 10 of 62, 24 of 188,
and 2 of 28 records in three stores, and every match named a file of another project, a
system unit, or a file on a host.

Medium: counted once on clones of the stores on 2026-12-21, against one pass of
verdicts. The threshold was set on the store it was counted on, and a lower one was not
tried with the built reason.
