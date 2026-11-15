+++
id = "live-run-shared-documents"
topic = "why a stem may cite an artifact that another record stores"
confidence = "high"
recheck = "Count the stems that cite each stored document in a store with vendor documents."

[[stem]]
provenance = "message"
who = "the session that set up an epistem store in a firmware and hardware repository"
where = "its second report to the coordinating session, 2026-11-15"
quote = "So each file is attached once with the command, and 17 other `document` stems carry the same `artifact` and `key`, written by hand."
observed = "2026-11-15"
expires = "2027-11-15"

[[stem]]
provenance = "message"
who = "the session that set up an epistem store in a firmware and hardware repository"
where = "its second report to the coordinating session, 2026-11-15"
quote = '`epistem artifact add epistem/.artifacts/<a>/<file> --record <b> --stem <n>` refuses: "is under record `<a>`, which does not match --record".'
observed = "2026-11-15"
expires = "2027-11-15"

[[stem]]
provenance = "source"
path = "src/artifact.rs"
quote = '"{} is stored under record `{}` and stays there: give `--stem <n>` to cite it from a stem of `{citing}`",'
+++

One vendor document is often evidence for several records: in a firmware and hardware
repository, 8 stored documents were cited by 17 more document stems in other records,
one schematic in seven. artifact add then refused to cite a file stored under another
record, so the stems were written by hand. It now writes such a citation with --record
and --stem, and the file is stored once.

High: the counts are the session's, and the refusal message is the one artifact add
printed before the change.
