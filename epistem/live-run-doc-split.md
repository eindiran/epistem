+++
id = "live-run-doc-split"
topic = "why doc-size offers an exemption and advises against splitting a doc"
confidence = "medium"
recheck = "Not a command. Give an agent a long procedure doc over the line limit and see whether it splits or exempts it."

[[stem]]
provenance = "message"
who = "the session that set up an epistem store in a firmware and hardware repository"
where = "its first report to the coordinating session, 2026-11-15"
quote = "Docs lost 167 lines net (218 without the generated `AGENTS.md`); the records are 1106 lines, most of it quoted evidence. The split procedures grew: bring-up 494 to 525 across four files."
observed = "2026-11-15"
expires = "2027-11-15"

[[stem]]
provenance = "message"
who = "the session that set up an epistem store in a firmware and hardware repository"
where = "its second report to the coordinating session, 2026-11-15"
quote = "| `documentation/turntable-bringup.md` (505 lines) | Merged the three step files back; exempted | One procedure followed in order at the bench. Everything left is steps, expected values and failure tables |"
observed = "2026-11-15"
expires = "2027-11-15"

[[stem]]
provenance = "source"
path = "src/docs.rs"
quote = 'const ADVICE: &str = "cut repetition, rationale, and history, and move findings to records. If it is one procedure or reference that has to be read whole, add the line `<!-- epistem:ignore doc-size: <reason> -->` to it. Do not split it into parts that are read in sequence";'
+++

Held to a 250-line limit, an agent split a 494-line bring-up procedure into four files
that are read in sequence, and the procedure grew to 525 lines. The owner found it worse
than the long file, so it was merged back into one doc of 505 lines with an exemption.
doc-size therefore advises cutting first, then the epistem:ignore tag for one procedure
read whole, and not splitting.

Medium: one doc and one owner's judgment.
