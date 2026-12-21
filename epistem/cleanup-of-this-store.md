+++
id = "cleanup-of-this-store"
topic = "what the cleanup of this repository's store found and changed"
confidence = "high"
recheck = "Run epistem check, epistem list --review, and epistem list --stale --within 30 in this repository, and compare the counts with the ones here."

[[stem]]
provenance = "measurement"
instrument = "epistem check, epistem list, and epistem stem refresh of this change, in this repository"
method = "counted before and after the cleanup: the warnings of the check, the records that need a recheck, and for each stem that was rechecked whether the evidence was the same"
value = "45 warnings before and 2 after; 18 records needing a recheck before and 1 after; command stems: 25 the same, 2 other output, 2 run corrected, 2 not rerun; message stems dated ahead: 28; web quotes: 15 the same, 4 reworded; records corrected: 8; records removed or merged: 0"
uncertainty = "none: counts"
samples = 1
by = "agent"
observed = "2026-12-21"
+++

The cleanup of this store with the epistem-cleanup skill removed and merged no record.
The store was five weeks old and had 62 records, and every one states a finding that
nothing else states. The work was in the evidence. Of 31 command stems, 25 printed the
recorded output, 2 printed other output that left the claim true, 2 had a run that no
longer printed what was recorded and print it again once corrected, and 2 need a Linux
host and stay expired. 28 message stems quote the reports of past sessions and got an
expiry five years after they were observed. Of 19 quotes of web pages read again, 15
were word for word and 4 had been reworded, one of them with a wider rule than before.
Eight records had a claim or a reason corrected: a count that the code had changed, a
timing taken on a store of four records, a step listed as untried that another store had
tried, and what a harness's documentation says now. epistem check went from 45 warnings
to 2, and the records that need a recheck from 18 to 1.

High: each number was counted in this cleanup on 2026-12-21, and the commands were run
on the machine that holds the store. The harness references were read as served that
day.
