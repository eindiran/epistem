#!/usr/bin/env bash
# Measures which repository variables git gives the pre-commit hook of a commit, and
# what a git command that inherits them does in a directory of its own. The record
# epistem/git-hook-environment.md quotes the output.
#
# Usage: scripts/measure-hook-env.sh
#
# Every repository is made under one temporary directory, which is removed on exit, and
# that directory is printed as WORK. git's global and system configuration are not read.
set -Eeuo pipefail

# The measurement must not start with the variables it is about.
while IFS= read -r name; do
    unset "$name"
done < <(git rev-parse --local-env-vars)
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=Measure GIT_AUTHOR_EMAIL=measure@example.invalid
export GIT_COMMITTER_NAME=Measure GIT_COMMITTER_EMAIL=measure@example.invalid

work=$(mktemp -d "${TMPDIR:-/tmp}/epistem-measure.XXXXXX")
work=$(cd "$work" && pwd -P)
trap 'rm -rf "$work"' EXIT

mask() {
    sed -e "s|$work|WORK|g" -e 's/[0-9a-f]\{40\}/COMMIT/g'
}

git init --quiet --initial-branch=main "$work/repo"
cd "$work/repo"
mkdir sub
printf 'one\n' > a.txt
printf 'two\n' > sub/b.txt
git add --all
git commit --quiet --message first
git worktree add --quiet -b side "$work/linked"

# The hook prints its variables. With INHERIT set it then runs, in a new directory, the
# commands that set up a repository for a test, with hooks off for the commit among them.
cat > .git/hooks/pre-commit << 'HOOK'
#!/usr/bin/env bash
printf '  GIT_DIR=%s GIT_INDEX_FILE=%s GIT_PREFIX=%s\n' \
    "${GIT_DIR-unset}" "${GIT_INDEX_FILE-unset}" "${GIT_PREFIX-unset}"
if [[ -n ${INHERIT-} ]]; then
    mkdir "$INHERIT"
    git init --quiet "$INHERIT" 2>&1 | sed 's/^/  git init: /'
    printf 'record\n' > "$INHERIT/r.md"
    git -C "$INHERIT" add --all 2>&1 | sed 's/^/  git add: /'
    git -C "$INHERIT" -c core.hooksPath=/dev/null commit --quiet --message store 2>&1 |
        sed 's/^/  git commit: /'
    if [[ -d $INHERIT/.git ]]; then
        printf '  the new directory has a repository of its own\n'
    else
        printf '  the new directory has no repository of its own\n'
    fi
fi
HOOK
chmod +x .git/hooks/pre-commit

{
    printf 'git %s\n' "$(git version | cut -d' ' -f3)"

    printf 'main worktree, git commit from the top:\n'
    printf 'x\n' >> a.txt
    git add a.txt
    git commit --quiet --message second

    printf 'main worktree, git commit from a subdirectory:\n'
    (cd sub && printf 'x\n' >> b.txt && git add b.txt && git commit --quiet --message third)

    printf 'main worktree, git commit --all:\n'
    printf 'y\n' >> a.txt
    git commit --quiet --all --message fourth

    printf 'linked worktree, git commit from the top:\n'
    (cd "$work/linked" && printf 'x\n' >> a.txt && git add a.txt &&
        git commit --quiet --message fifth)

    printf 'linked worktree, with the setup commands run from the hook:\n'
    cd "$work/linked"
    before=$(git rev-parse HEAD)
    printf 'z\n' >> a.txt
    git add a.txt
    if INHERIT=$work/own git commit --quiet --message sixth > "$work/commit.log" 2>&1; then
        outcome=made
    else
        outcome=failed
    fi
    # The hook's lines are indented already.
    sed 's/^\([^ ]\)/  \1/' "$work/commit.log"
    printf '  the commit that ran the hook: %s\n' "$outcome"
    printf '  commits on the branch of the linked worktree since: %s\n' \
        "$(git log --format=%s "$before"..HEAD | paste -sd, -)"
    printf '  files in its newest commit: %s\n' \
        "$(git ls-tree -r --name-only HEAD | paste -sd, -)"
} 2>&1 | mask
