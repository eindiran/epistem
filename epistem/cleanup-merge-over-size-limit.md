+++
id = "cleanup-merge-over-size-limit"
topic = "why epistem merge takes --stems"
confidence = "high"
recheck = "In a store whose records are near the size limit, run epistem merge for two records that state one finding, without --stems."

[[stem]]
provenance = "measurement"
instrument = "epistem merge, in a clone of a private store of 188 records"
method = "ran each of 7 proposed merges with every stem, and read the size in each refusal"
value = "6 refused at 4589, 4759, 4990, 5224, 5558, and 6153 bytes; 1 merged"
uncertainty = "none: counts and sizes as printed"
samples = 7
by = "agent"
observed = "2026-12-21"

[[stem]]
provenance = "source"
path = "documentation/checks.md"
quote = "- At most 4096 bytes per record file"
+++

Two records that state one finding rarely fit in one record with all their stems. Of 7
merges that a cleanup of a private store of 188 records proposed, 6 were refused by the
4096-byte limit when every stem moved: the merged files would have been 4589 to 6153
bytes, since four of the surviving records were already over 3900. The verdicts
themselves named the one or two stems worth keeping. epistem merge therefore takes
--stems with the numbers of the stems to move, or none, and a refusal for size says so.
With none, the surviving record keeps the evidence it was judged against and takes the
place of the other one, which is what a record that a newer one supersedes needs.

High for the counts: each merge was run on a clone of that store on 2026-12-21. One
store, written by agents that fill records close to the limit.
