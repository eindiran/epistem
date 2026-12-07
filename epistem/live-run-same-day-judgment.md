+++
id = "live-run-same-day-judgment"
topic = "why assess records a digest of the stems it judged"
confidence = "high"
recheck = "Assess and commit a record, change a stem the same day, and run epistem assess and epistem check."

[[stem]]
provenance = "message"
who = "the session that set up an epistem store in a firmware and hardware repository"
where = "its second report to the coordinating session, 2026-11-15"
quote = '`epistem check` cannot be satisfied when a record assessed and committed today has its stems changed again today: `assessed` is a date, so it "did not change". That hit `ebb-pin-map` and `ebb-flash-boot-stage`.'
observed = "2026-11-15"
expires = "2027-11-15"

[[stem]]
provenance = "source"
path = "src/record.rs"
quote = '''
/// The length of `judged`, in hexadecimal characters. 64 bits tell one set of stems from
/// another, which is all the field is for.
pub(crate) const JUDGED_LEN: usize = 16;
'''
+++

A record assessed and committed one day, whose stems changed again that day, could not
pass confidence-unchanged by running assess again: assessed is a date and stayed the
same. In a live run it hit two records, and the writer changed confidence to get past
the check. assess now writes judged, a digest of the stems, which tells a judgment made
after the change from one made before it.

High: the live run reported both records, and the unit tests in src/confidence.rs
reproduce the case.
