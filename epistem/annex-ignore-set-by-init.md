+++
id = "annex-ignore-set-by-init"
topic = "when git-annex sets annex-ignore on a remote by itself"
confidence = "high"
recheck = "From the repository root, run the `run` line of each `command` stem and compare what it prints with `output`. The first needs python3."

[[stem]]
provenance = "command"
run = "cargo build --quiet && scripts/measure-annex-init.sh ignore target/debug/epistem"
output = '''
git-annex 10.20261113, Darwin
git annex init: Remote origin not usable by git-annex; setting annex-ignore
git annex init: http://127.0.0.1:PORT/project.git/config download failed: File not found
git config: remote.origin.annex-ignore-auto=true
git config: remote.origin.annex-ignore=true
the server answered: "GET /project.git/config HTTP/1.1" 404
'''
observed = "2026-11-15"
expires = "2027-05-15"

[[stem]]
provenance = "command"
run = "curl -s -o /dev/null -m 20 -w '%{http_code}\\n' https://github.com/git/git.git/config"
output = '''
404
'''
observed = "2026-11-15"
expires = "2027-05-15"

[[stem]]
provenance = "message"
who = "a coding agent that set up an epistem store in another repository"
where = "its report, relayed in the task that asked for this record"
quote = 'Observed in a repository whose `origin` is a private GitHub remote over HTTPS: the probe got "Not Found" and git-annex wrote `remote.origin.annex-ignore = true` to `.git/config`.'
observed = "2026-11-15"
expires = "2027-05-15"

[[stem]]
provenance = "record"
id = "annex-description-publication"
+++

`git annex init` tries to read the configuration of each remote. For an HTTP remote it
downloads `<url>/config`, and when that fails it writes
`remote.<name>.annex-ignore = true` and `remote.<name>.annex-ignore-auto = true` to
`.git/config`. GitHub answers 404 for that file, so `epistem init` in a clone of a
GitHub repository over HTTPS leaves both settings on `origin`. What they do is in the
[git-annex manual](https://git-annex.branchable.com/git-annex/): annexed content is not
stored on that remote by default, and the git repository is still synced. epistem leaves
them as they are. A clone whose `git-annex` branch has a git-lfs special remote with
that URL does not get them (`epistem/annex-git-lfs-github.md`).

High: the script served an empty directory over HTTP, so the download got 404, and
printed what `git annex init` said and wrote, with git-annex 10.20261113 on macOS. That
GitHub answers 404 was checked on one public repository, and the private one comes from
one report. The effect on a sync is measured in the record cited last.
