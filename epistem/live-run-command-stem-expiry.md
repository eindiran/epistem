+++
id = "live-run-command-stem-expiry"
topic = "how command stems written in one session expire"
confidence = "high"
assessed = "2026-12-21"
judged = "8c65cd03aa34807f"
recheck = "List the expires dates of the command stems in a store built in one session."

[[stem]]
provenance = "message"
who = "the session that set up an epistem store in a firmware and hardware repository"
where = "its first report to the coordinating session, 2026-11-15"
quote = "The 37 `command` stems expire on 2026-12-15. The other stems are 20 `source`, 17 `document` and 9 `record`"
observed = "2026-11-15"
expires = "2027-11-15"

[[stem]]
provenance = "message"
who = "the session that set up an epistem store in a firmware and hardware repository"
where = "its first report to the coordinating session, 2026-11-15"
quote = "No provenance fits a commit message. `command` stems on `git log -1 --format=%b <sha> | sed -n 'a,bp'` work and can be rerun, but they expire in 30 days although the text cannot change."
observed = "2026-11-15"
expires = "2027-11-15"

[[stem]]
provenance = "source"
path = "src/provenance.rs"
quote = "pub(crate) const DEFAULT_EXPIRY_DAYS: i32 = 30;"

[[stem]]
provenance = "measurement"
instrument = "grep for the expires date in this store, after its cleanup of 2026-12-21"
method = "counted the stems that expire on 2027-01-20 and the records that hold them"
value = "20 stems in 10 records"
uncertainty = "none: a count"
samples = 1
by = "agent"
observed = "2026-12-21"
+++

A store built in one session has its command stems expire on one day: all 37 in a
firmware and hardware repository expire on 2026-12-15, 30 days after they were written.
Some quoted text that cannot change, a commit message or a vendor file pinned by commit,
through git log or sed. source stems with rev= now hold such text with no expiry. A
cleanup that rechecks a store in one session ends the same way: after the cleanup of
this store on 2026-12-21, 20 stems in 10 records expire on 2027-01-20.

High: the count and the date are from the session's report, and 30 days is the default
that stem add writes.
