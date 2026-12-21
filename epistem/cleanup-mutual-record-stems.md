+++
id = "cleanup-mutual-record-stems"
topic = "what two records that cite each other in record stems cost, and the fix"
confidence = "high"
recheck = "Run epistem list --review and look for 'cites this record in turn'. Remove one of the two record stems and list the hypotheses again."

[[stem]]
provenance = "measurement"
instrument = "epistem list --state hypothesis and epistem list --review, in a clone of a private store of 188 records"
method = "counted the hypotheses and the reason given for each, removed one record stem from each of two pairs with epistem stem remove, and counted again"
value = "22 hypotheses: 12 with no stems, 6 that cite each other in pairs, 4 that cite a hypothesis. After the two removals in the copy, which by then had one stemless hypothesis fewer: 21 before, 15 after"
uncertainty = "none: counts"
samples = 1
by = "agent"
observed = "2026-12-21"

[[stem]]
provenance = "source"
path = "documentation/design.md"
quote = '''
- A record is grounded when it has at least one stem and every record that its `record`
  stems name is grounded. Records that cite only each other, or themselves, never are,
  so a second record citing a guess does not make the guess supported.
'''
+++

Agents use record stems as cross-references, and two records that cite each other are
both listed as hypotheses whatever other evidence they hold, as is every record that
cites one of them. In a private store of 188 records, 22 were hypotheses, and only 12 of
those had no stems: 6 were three pairs that cite each other, and 4 cited a hypothesis.
Removing one record stem from each of two pairs moved 6 records to supported. A cleanup
takes out the stem of the record whose claim does not follow from the other, and keeps
the cross-reference as a pointer in the body, which is not evidence.

High for the counts: read from epistem list on a clone of that store on 2026-12-21,
before and after the two removals. One store.
