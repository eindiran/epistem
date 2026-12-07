+++
id = "sha256-line-endings"
topic = "how the digest of a file is taken where a checkout changes its line endings"
confidence = "high"
recheck = "Run the run line of the command stem and compare what it prints with output. Only the first line, the version of git, should differ."

[[stem]]
provenance = "command"
run = "scripts/measure-git-reads.sh eol"
output = '''
git 2.56.1
no setting:
  a text file with Windows line endings: git stores it as it is
core.autocrlf=true:
  a text file with Windows line endings: git stores it with Unix line endings
  a file with a NUL byte: git stores it as it is
  a text file with Unix line endings: git stores it with Unix line endings
  a text file with the attribute -text: git stores it as it is
core.autocrlf=input:
  a text file with Windows line endings: git stores it with Unix line endings
no setting, attributes text eol=crlf:
  a text file with Windows line endings: git stores it with Unix line endings
objects written by the measurement: 0
'''
observed = "2026-12-07"
expires = "2027-12-07"

[[stem]]
provenance = "source"
path = "src/state.rs"
quote = '''
pub(crate) fn file_digest(repo: &Path, path: &str, bytes: &[u8]) -> Result<String, Error> {
    if !bytes.windows(2).any(|pair| pair == b"\r\n") {
        return Ok(sha256_hex(bytes));
    }
    let mut unix = Vec::with_capacity(bytes.len());
    for (index, byte) in bytes.iter().enumerate() {
        if *byte != b'\r' || bytes.get(index + 1) != Some(&b'\n') {
            unix.push(*byte);
        }
    }
    // git says what it would store by the id it gives the content.
    let stored = git::object_id(repo, Some(path), bytes)?;
    let converted = stored.is_some() && stored == git::object_id(repo, None, &unix)?;
    Ok(sha256_hex(if converted { &unix } else { bytes }))
}
'''
+++

A sha256 field holds the digest of the file's bytes, except for a file that has Windows
line endings in the checkout and that git stores with Unix ones (core.autocrlf, an eol
attribute): its digest is of the bytes with Unix line endings. The digest is then the
same in a checkout with core.autocrlf=true and in one without, where 0.1.0 reported a
source-drift error for every such file. epistem asks git whether it converts the file by
comparing two object ids from git hash-object, which applies the conversions of a path
with --path and writes nothing: the id of the bytes as the file at its path, and the id
of the bytes with Unix line endings as they are. Where the two differ, as for a file
with a NUL byte or the attribute -text, the line endings are content and the digest is
of the bytes. A recorded digest of the bytes as the checkout has them still matches, so
stems written before this rule pass where they were written. Only a file that contains a
carriage return before a newline costs the two git processes.

High: measured with the script on the day recorded, and tests/cli/check.rs runs the
check in a repository with core.autocrlf=true. Conversions other than line endings, such
as a git-lfs filter, are not covered: such a file has the digest of its bytes in the
checkout.
