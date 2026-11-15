#!/usr/bin/env bash
# Shows what `git annex add --json` does with a file whose name is not ASCII when no
# locale is set, under `C`, under `C.UTF-8`, and under a locale name that is not
# installed, and with an ASCII name under `C` for comparison.
# epistem/annex-c-locale.md quotes the output.
#
# Usage: scripts/measure-annex-locale.sh
#
# The caller's locale variables are cleared, so each case runs with only the assignment
# printed on its line. Each case gets a new repository under one temporary directory,
# which is removed on exit. git's global and system configuration are not read. The
# output holds no path, UUID, or time, so two runs on one machine print the same text.
set -Eeuo pipefail

die() {
    printf '%s: %s\n' "${0##*/}" "$1" >&2
    exit 1
}

# Runs a command that has to succeed and keeps its output out of the measurement.
quiet() {
    if ! "$@" > "$work/last.log" 2>&1; then
        cat "$work/last.log" >&2
        die "failed: $*"
    fi
}

# Adds a file named $1 in a new repository, with the environment assignments that follow
# it. Prints what git-annex wrote to either stream, its exit code, and whether the file
# was annexed.
add_case() {
    local file=$1 code=0 dir
    shift
    dir=$(mktemp -d "$work/repo.XXXXXX")
    cd "$dir"
    quiet git init --quiet --initial-branch=main .
    quiet git annex init measure
    printf 'image bytes\n' > "$file"
    printf '$ %sgit annex add --json %s\n' "${*:+$* }" "$file"
    env "$@" git annex add --json "$file" 2>&1 || code=$?
    printf 'exit %s\n' "$code"
    # A locked add replaces the file with a symbolic link into the annex.
    if [[ -L $file ]]; then
        printf 'annexed: yes\n'
    else
        printf 'annexed: no\n'
    fi
}

[[ $# -eq 0 ]] || die "takes no arguments"
command -v git-annex > /dev/null || die "git-annex is not on PATH"

while IFS= read -r name; do
    unset "$name"
done < <(compgen -e | grep -E '^(LANG|LANGUAGE|LC_[A-Z]+)$')
# git sets some of these for the hooks of a commit. The repositories made here must not
# use that commit's index.
while IFS= read -r name; do
    unset "$name"
done < <(git rev-parse --local-env-vars)
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=Measure GIT_AUTHOR_EMAIL=measure@example.invalid
export GIT_COMMITTER_NAME=Measure GIT_COMMITTER_EMAIL=measure@example.invalid

work=$(mktemp -d "${TMPDIR:-/tmp}/epistem-measure.XXXXXX")
cleanup() {
    # Annexed content is read-only, and so is the directory that holds it.
    chmod -R u+w "$work"
    rm -rf "$work"
}
trap cleanup EXIT

printf 'git-annex %s, %s\n' "$(git annex version --raw)" "$(uname -s)"
# Only glibc answers this.
if libc=$(getconf GNU_LIBC_VERSION 2> /dev/null); then
    printf '%s\n' "$libc"
fi
# macOS lists some 300 locales, so only the count and these names are printed.
printf 'locale -a: %s names, C and POSIX among them:\n' "$(locale -a | wc -l | tr -d ' ')"
locale -a | grep -E '^(C|POSIX)(\.|$)'

# "naive.png" with U+00EF for the i, in UTF-8.
accented=$'na\xc3\xafve.png'
add_case "$accented"
add_case "$accented" LC_ALL=C
add_case "$accented" LC_ALL=C.UTF-8
# No system has a locale of this name.
add_case "$accented" LC_ALL=xx_XX.UTF-8
add_case plain.png LC_ALL=C
