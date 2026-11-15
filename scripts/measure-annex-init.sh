#!/usr/bin/env bash
# Measures when git-annex initializes a clone that epistem runs in, what that writes, how
# to stop it, which pushes publish the clone's description, and what git-annex does about
# a remote it cannot read. The records in epistem/ that cite this script quote its output.
#
# Usage: scripts/measure-annex-init.sh <triggers|switches|publication|ignore> [<epistem>]
#
# <epistem> is the binary to measure, `epistem` on PATH by default. Every repository is
# made under one temporary directory, which is removed on exit. git's global and system
# configuration are not read. UUIDs, the clone's `user@host:path` description, timestamps,
# and the port of the local HTTP server are masked, so two runs on one machine print the
# same text. `ignore` needs python3 for that server.
set -Eeuo pipefail

usage() {
    printf 'usage: %s <triggers|switches|publication|ignore> [<epistem>]\n' "${0##*/}" >&2
    exit 2
}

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

mask() {
    sed -E \
        -e 's/[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}/UUID/g' \
        -e 's/[^ @:=]+@[^ :]+:[^ ]+/USER@HOST:PATH/g' \
        -e 's/timestamp=[0-9.]+s/timestamp=T/g'
}

# Whether git-annex has initialized the repository in the current directory.
annex_uuid() {
    if git config --get annex.uuid > /dev/null; then
        printf 'set\n'
    else
        printf 'unset\n'
    fi
}

# Makes a store in $work/$1 and commits it. With $2 = artifact, its record cites one
# annexed file.
make_store() {
    local dir=$work/$1
    quiet git init --quiet --initial-branch=main "$dir"
    cd "$dir"
    # Given a description, so that the default one is recorded only for the clones.
    quiet git annex init origin
    quiet "$epistem" init
    quiet "$epistem" new demo --topic "a record for the measurement" --confidence low \
        --recheck "Run the measurement again." --claim "A claim."
    if [[ $2 == artifact ]]; then
        printf 'capture\n' > "$work/capture.bin"
        quiet "$epistem" stem add demo measurement instrument=none method="a fixed file" \
            value="one line" uncertainty=none samples=1 by=agent
        quiet "$epistem" artifact add "$work/capture.bin" --record demo --stem 1
    fi
    quiet git add --all
    quiet git commit --quiet --message store
}

# Clones the store $work/$1 into $work/$2 and changes into the clone.
enter_clone() {
    quiet git clone --quiet "$work/$1" "$work/$2"
    cd "$work/$2"
}

# Prints the exit code of `epistem check` in the current directory. What the check
# printed on standard error is left in $work/check.err.
check_code() {
    local code=0
    "$epistem" check > /dev/null 2> "$work/check.err" || code=$?
    printf '%s\n' "$code"
}

# Runs `epistem check` where findings do not matter. Exit 1 is findings. Exit 2 means
# the check could not run.
check_ran() {
    local code
    code=$(check_code)
    if [[ $code -gt 1 ]]; then
        cat "$work/check.err" >&2
        die "epistem check exited with $code"
    fi
}

triggers() {
    local command hooks origin_uuid
    make_store with artifact
    origin_uuid=$(git config --get annex.uuid)
    make_store without none

    enter_clone with clone
    printf 'fresh clone: annex.uuid %s\n' "$(annex_uuid)"
    for command in "list" "show demo" "index" "new other --topic t --draft"; do
        # Each entry is a command line, split into words here.
        # shellcheck disable=SC2086
        quiet "$epistem" $command
        printf 'after epistem %s: annex.uuid %s\n' "$command" "$(annex_uuid)"
    done
    git config --local --list | sort > "$work/config.before"
    check_ran
    printf 'after epistem check: annex.uuid %s\n' "$(annex_uuid)"

    git config --local --list | sort > "$work/config.after"
    comm -13 "$work/config.before" "$work/config.after" | mask | sed 's/^/git config: /'
    grep -v '^$' .git/info/attributes | sed 's|^|.git/info/attributes: |'
    hooks=$(find .git/hooks -type f ! -name '*.sample' | sed 's|.*/||' | sort | tr '\n' ' ')
    printf 'hooks: %s\n' "${hooks% }"
    if [[ -d .git/annex ]]; then
        printf '.git/annex: created\n'
    else
        printf '.git/annex: absent\n'
    fi
    git show git-annex:uuid.log | grep -v "$origin_uuid" | mask \
        | sed 's/^/uuid.log on the git-annex branch: /'

    enter_clone with second-clone
    quiet "$epistem" artifact get .artifacts/demo/capture.bin
    printf 'after epistem artifact get in a second clone: annex.uuid %s\n' "$(annex_uuid)"

    enter_clone without plain-clone
    check_ran
    printf 'store without artifacts, after epistem check: annex.uuid %s\n' "$(annex_uuid)"
}

switches() {
    local code
    make_store with artifact

    enter_clone with noannex-clone
    touch .noannex
    code=$(check_code)
    printf '.noannex: epistem check exit %s; annex.uuid %s\n' "$code" "$(annex_uuid)"
    mask < "$work/check.err"

    enter_clone with pre-init-clone
    git config annex.pre-init-command false
    code=$(check_code)
    printf 'annex.pre-init-command=false: epistem check exit %s; annex.uuid %s\n' \
        "$code" "$(annex_uuid)"
    mask < "$work/check.err"
}

# The number of repositories described on the origin's git-annex branch.
origin_descriptions() {
    git -C "$work/with" show git-annex:uuid.log | wc -l | tr -d ' '
}

publication() {
    make_store with artifact

    enter_clone with clone
    check_ran
    printf 'clone initialized by git-annex: annex.uuid %s\n' "$(annex_uuid)"
    printf 'uuid.log lines on the origin, before a push: %s\n' "$(origin_descriptions)"
    quiet git push --quiet origin HEAD:refs/heads/topic
    printf 'after git push origin HEAD:refs/heads/topic: %s\n' "$(origin_descriptions)"
    quiet git push --quiet origin --all
    printf 'after git push origin --all: %s\n' "$(origin_descriptions)"

    enter_clone with second-clone
    check_ran
    printf 'second clone initialized by git-annex, before a sync: %s\n' \
        "$(origin_descriptions)"
    quiet git annex sync --no-content
    printf 'after git annex sync --no-content: %s\n' "$(origin_descriptions)"

    enter_clone with ignored-clone
    # What git-annex sets by itself for a remote it cannot read. See `ignore`.
    git config remote.origin.annex-ignore true
    check_ran
    printf 'third clone with remote.origin.annex-ignore=true, before a sync: %s\n' \
        "$(origin_descriptions)"
    quiet git annex sync --no-content
    printf 'after git annex sync --no-content: %s\n' "$(origin_descriptions)"
    printf 'remote.origin.annex-ignore after the sync: %s\n' \
        "$(git config --get remote.origin.annex-ignore)"
}

# Serves an empty directory over HTTP on a free local port, so that every request is
# answered with 404, and sets $port.
serve_nothing() {
    mkdir "$work/served"
    python3 -u -m http.server 0 --bind 127.0.0.1 --directory "$work/served" \
        > "$work/server.log" 2>&1 &
    server=$!
    for _ in $(seq 40); do
        port=$(sed -n 's/.* port \([0-9][0-9]*\) .*/\1/p' "$work/server.log" | head -n 1)
        [[ -n $port ]] && return
        sleep 0.25
    done
    die "the HTTP server did not start"
}

ignore() {
    command -v python3 > /dev/null || die "python3 is not on PATH"
    serve_nothing
    quiet git init --quiet --initial-branch=main "$work/hosted"
    cd "$work/hosted"
    quiet git remote add origin "http://127.0.0.1:$port/project.git"
    # git-annex does not connect to a local address unless it is allowed to.
    git config annex.security.allowed-ip-addresses 127.0.0.1
    git config --local --list | sort > "$work/config.before"
    quiet git annex init hosted
    grep -E 'annex-ignore|download failed' "$work/last.log" \
        | sed -E -e 's/^ +//' -e "s/:$port/:PORT/" -e 's/^/git annex init: /'
    git config --local --list | sort > "$work/config.after"
    comm -13 "$work/config.before" "$work/config.after" | grep '^remote\.' \
        | sed 's/^/git config: /'
    grep -o '"GET [^"]*" [0-9]*' "$work/server.log" | sed 's/^/the server answered: /'
}

[[ $# -ge 1 && $# -le 2 ]] || usage
section=$1
epistem=${2:-epistem}
case $section in
    triggers | switches | publication | ignore) ;;
    *) usage ;;
esac

# The script changes directory, so a path to the binary is made absolute.
if [[ $epistem == */* ]]; then
    [[ -x $epistem ]] || die "$epistem is not an executable file"
    epistem=$(cd "$(dirname "$epistem")" && pwd)/$(basename "$epistem")
else
    command -v "$epistem" > /dev/null || die "$epistem is not on PATH"
    epistem=$(command -v "$epistem")
fi
command -v git-annex > /dev/null || die "git-annex is not on PATH"

export LC_ALL=C
# git sets some of these for the hooks of a commit, and a test run from such a hook
# passes them on. The repositories made here must not use that commit's index.
while IFS= read -r name; do
    unset "$name"
done < <(git rev-parse --local-env-vars)
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=Measure GIT_AUTHOR_EMAIL=measure@example.invalid
export GIT_COMMITTER_NAME=Measure GIT_COMMITTER_EMAIL=measure@example.invalid
# The stores are dated today, and epistem has to agree on what today is.
unset EPISTEM_TODAY

work=$(mktemp -d "${TMPDIR:-/tmp}/epistem-measure.XXXXXX")
work=$(cd "$work" && pwd -P)
server=
port=
cleanup() {
    if [[ -n $server ]]; then
        kill "$server" 2> /dev/null || true
        # Reaped here, so that the shell does not report how the server ended.
        wait "$server" 2> /dev/null || true
    fi
    # Annexed content is read-only, and so is the directory that holds it.
    chmod -R u+w "$work"
    rm -rf "$work"
}
trap cleanup EXIT

printf 'git-annex %s, %s\n' "$(git annex version --raw)" "$(uname -s)"
case $section in
    triggers) triggers ;;
    switches) switches ;;
    publication) publication ;;
    ignore) ignore ;;
esac
