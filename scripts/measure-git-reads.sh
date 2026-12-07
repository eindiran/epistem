#!/usr/bin/env bash
# Measures two things about git commands that epistem uses to read a repository. The
# records epistem/git-diff-writes-index.md and epistem/sha256-line-endings.md quote the
# output.
#
# Usage: scripts/measure-git-reads.sh index|eol
#
#   index  which commands write the index of a repository after a tracked file's
#          timestamp changed, and what each lists as changed
#   eol    what git would store for a file that a checkout gave Windows line endings
#
# Every repository is made under one temporary directory, which is removed on exit.
# git's global and system configuration are not read.
set -Eeuo pipefail

while IFS= read -r name; do
    unset "$name"
done < <(git rev-parse --local-env-vars)
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=Measure GIT_AUTHOR_EMAIL=measure@example.invalid
export GIT_COMMITTER_NAME=Measure GIT_COMMITTER_EMAIL=measure@example.invalid

work=$(mktemp -d "${TMPDIR:-/tmp}/epistem-measure.XXXXXX")
trap 'rm -rf "$work"' EXIT

git init --quiet --initial-branch=main "$work/repo"
cd "$work/repo"

year=2000

index_digest() {
    git hash-object --no-filters .git/index
}

# Runs a command after the timestamp of src/a.rs moved, and prints whether the index
# file changed and which paths the command listed.
after_a_touch() {
    local label=$1
    shift
    # A timestamp that the index does not hold yet. git leaves the index alone for a
    # file that changed in the second the index was written, so the present will not do.
    year=$((year + 1))
    touch -t "${year}01010000" src/a.rs
    local before listed
    before=$(index_digest)
    listed=$("$@" | tr '\0' ' ')
    if [[ $before == "$(index_digest)" ]]; then
        printf '%s: index not written, lists [%s]\n' "$label" "${listed% }"
    else
        printf '%s: index written, lists [%s]\n' "$label" "${listed% }"
    fi
}

measure_index() {
    mkdir src
    printf 'a\n' > src/a.rs
    printf 'b\n' > src/b.rs
    git add src
    git commit --quiet --message first
    printf 'new\n' > src/new.rs
    git add --intent-to-add src/new.rs

    after_a_touch 'git diff HEAD' git diff --name-only -z HEAD -- src
    after_a_touch 'git diff HEAD with GIT_OPTIONAL_LOCKS=0' \
        env GIT_OPTIONAL_LOCKS=0 git diff --name-only -z HEAD -- src
    after_a_touch 'git diff-index HEAD' \
        git diff-index --ita-invisible-in-index --name-only -z HEAD -- src
    after_a_touch 'git diff --cached HEAD' git diff --cached --name-only -z HEAD -- src
    after_a_touch 'git diff-index --cached HEAD' \
        git diff-index --cached --ita-invisible-in-index --name-only -z HEAD -- src
    after_a_touch 'git diff --diff-filter=A' git diff --name-only --diff-filter=A -z -- src
    after_a_touch 'git diff-files --diff-filter=A' \
        git diff-files --ita-invisible-in-index --name-only --diff-filter=A -z -- src
}

# The object id git would give the bytes on standard input as the file at a path, with
# the conversions of that path, and the id of the bytes as they are.
as_stored() {
    git hash-object --path="$1" --stdin
}

as_they_are() {
    git hash-object --no-filters --stdin
}

compare() {
    local label=$1 path=$2
    local stored unix
    stored=$(as_stored "$path" < "$work/repo/$path")
    unix=$(sed 's/\r$//' "$path" | as_they_are)
    if [[ $stored == "$unix" ]]; then
        printf '%s: git stores it with Unix line endings\n' "$label"
    elif [[ $stored == "$(as_they_are < "$path")" ]]; then
        printf '%s: git stores it as it is\n' "$label"
    else
        printf '%s: git stores something else\n' "$label"
    fi
}

measure_eol() {
    printf 'one\r\ntwo\r\n' > text.csv
    printf 'one\r\ntwo\r\n' > kept.csv
    printf 'one\r\n\0two\r\n' > data.bin
    printf 'one\ntwo\n' > unix.csv

    printf 'no setting:\n'
    compare '  a text file with Windows line endings' text.csv

    git config core.autocrlf true
    printf 'core.autocrlf=true:\n'
    compare '  a text file with Windows line endings' text.csv
    compare '  a file with a NUL byte' data.bin
    compare '  a text file with Unix line endings' unix.csv
    printf 'kept.csv -text\n' > .gitattributes
    compare '  a text file with the attribute -text' kept.csv

    git config core.autocrlf input
    printf 'core.autocrlf=input:\n'
    compare '  a text file with Windows line endings' text.csv

    git config --unset core.autocrlf
    printf '*.csv text eol=crlf\nkept.csv -text\n' > .gitattributes
    printf 'no setting, attributes text eol=crlf:\n'
    compare '  a text file with Windows line endings' text.csv

    printf 'objects written by the measurement: %s\n' \
        "$(git count-objects | cut -d' ' -f1)"
}

printf 'git %s\n' "$(git version | cut -d' ' -f3)"
case ${1-} in
    index) measure_index ;;
    eol) measure_eol ;;
    *)
        printf 'usage: %s index|eol\n' "$0" >&2
        exit 2
        ;;
esac
