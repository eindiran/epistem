+++
id = "annex-git-lfs-github"
topic = "whether a GitHub repository can hold its own annex content through git-lfs"
confidence = "medium"
assessed = "2026-12-06"
judged = "6064cc34a510f0bf"
recheck = "Run the run line of each command stem and compare what it prints with output. The second clones the repository into a temporary directory."

[[stem]]
provenance = "command"
run = "git show git-annex:remote.log"
output = '''
6fbee694-bdeb-4d3b-864b-866727575b14 autoenable=true encryption=none name=github-lfs type=git-lfs url=https://github.com/eindiran/epistem.git timestamp=1794789403s
'''
observed = "2026-11-15"
expires = "2026-12-15"

[[stem]]
provenance = "command"
run = "d=$(mktemp -d) && git clone -q https://github.com/eindiran/epistem.git \"$d/c\" && epistem --root \"$d/c\" artifact get .artifacts/eval-runs/agent-docs-eval-README.md >/dev/null && shasum -a 256 \"$d/c/epistem/.artifacts/eval-runs/agent-docs-eval-README.md\" | cut -c1-64 && git -C \"$d/c\" config --get-regexp '^remote\\.origin\\.annex-(git-lfs|ignore)'"
output = '''
1cbacaa433ee5fc203116ef1e784527f3dcc8bf128a2764dc9642b95fe88f897
remote.origin.annex-git-lfs true
'''
observed = "2026-11-15"
expires = "2026-12-15"

[[stem]]
provenance = "message"
who = "the coding agent that ran the setup"
where = "its session, reading the output of git annex copy --to github-lfs --debug <file>"
quote = 'With the credential that git push used, the requests to /info/lfs/objects/batch answered 401 without a credential, then 422 and 200 with it for the download operation, then 401 without it and 403 with it for the upload operation. The 403 body was {"message":"Bad credentials"}. With an OAuth token that has the repo scope, git annex copy --to github-lfs stored all four artifacts.'
observed = "2026-11-15"
expires = "2026-12-15"

[[stem]]
provenance = "record"
id = "annex-ignore-set-by-init"

[[stem]]
provenance = "command"
run = "gh repo view eindiran/epistem --json visibility --jq .visibility"
output = '''
PUBLIC
'''
observed = "2026-12-06"
expires = "2027-01-05"
+++

With git-annex 10.20261113 on macOS, a GitHub repository holds its own annex
content as a [git-lfs special
remote](https://git-annex.branchable.com/special_remotes/git-lfs/) whose url is the
repository's HTTPS URL, created with `autoenable=true`, once the `git-annex` branch is
pushed. In a fresh clone `epistem artifact get` then fetches an artifact with no setup:
git-annex initializes the clone, treats `origin` as the git-lfs remote, and does not set
`annex-ignore` on it, unlike the case in the record cited last.

An upload needs a credential that GitHub accepts for LFS writes. The credential that
pushed commits over the same URL was accepted for the download batch request and refused
for the upload with 403 and `Bad credentials`. The upload succeeded with an OAuth token
that has the `repo` scope.

The repository was private for these runs and has been public since 2026-12-06.

Medium: one repository and one machine. The fresh-clone result is one run, and what kind
of credential was refused is not known.
