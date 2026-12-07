+++
id = "write-gate"
topic = "what a write command checks before it writes a record, and what counts as new"
confidence = "high"
assessed = "2026-12-07"
judged = "b7153c0d757266aa"
recheck = "Run cargo test --test cli an_error_that_a_write_only_moves a_record_over_its_size_limit. For the count, repeat the method of the measurement stem."

[[stem]]
provenance = "measurement"
instrument = "GIT_TRACE written to a file, counting the lines that start a git process"
method = "one epistem stem add of a command stem in a scratch store of 40 records with one source stem each, with the 0.1.0 binary and with the binary of this change, macOS, git 2.56.1"
value = "83 git processes with 0.1.0, 80 of them git check-ignore; 5 after the change, 2 of them git check-ignore"
uncertainty = "none, a count"
samples = 1
by = "agent"
observed = "2026-12-07"

[[stem]]
provenance = "source"
path = "src/content.rs"
quote = '''
/// What a finding says, with each number in its message left out. A write moves those
/// numbers and the error stays the same one: the stems after a removed stem are numbered
/// again, a file over its limit changes size, a line of the body moves down.
fn without_positions(finding: &Finding) -> String {
    let mut text = format!("{}\0{}\0", finding.check, finding.location);
    let mut in_number = false;
    for character in finding.message.chars() {
        if !character.is_ascii_digit() {
            text.push(character);
        } else if !in_number {
            text.push('#');
        }
        in_number = character.is_ascii_digit();
    }
    text
}
'''
+++

A command that writes a record checks that record alone, as it was and as it would be,
and refuses when the second has an error that the first does not. Errors are compared
without the numbers in their messages and counted, since a write moves a stem number, a
size, or a line number of an error that stays. In 0.1.0 the whole store was checked
twice and messages were compared whole: stem remove was refused when a later stem
already had an error, a record over its size limit could not be cut in steps, and one
stem add in a store of 40 records started 83 git processes. No check of a record reads
another record, apart from the ids that a record stem may name, so checking one record
loses nothing.

High: the two refusals were reproduced with 0.1.0 and are tests now, and the process
counts were taken on the day recorded.
