+++
id = "annex-min-version"
topic = "why the minimum git-annex version is 10.20261026"
confidence = "high"
assessed = "2026-11-14"
recheck = "Read the CVE-2026-112818 entry at https://git-annex.branchable.com/security/ and compare it with `MIN_VERSION` in `src/annex.rs`. Check the page for a later hole that needs a newer minimum."

[[stem]]
provenance = "post"
url = "https://git-annex.branchable.com/security/"
quote = '''
CVE-2026-112818: git-annex was vulnerable to a private data exfiltration attack.

Joey Hess discovered this attack.

This security hole was fixed in git-annex 10.20261026.'''
observed = "2026-11-14"
expires = "2027-05-14"

[[stem]]
provenance = "source"
path = "src/annex.rs"
quote = '''
pub(crate) const MIN_VERSION: Version = Version {
    major: 10,
    date: 20_261_026,
};
'''
+++

git-annex 10.20261026 is the release that fixed CVE-2026-112818, a private data exfiltration attack. epistem does not run an older git-annex on a repository.

High: read from the git-annex security page on the day recorded.
