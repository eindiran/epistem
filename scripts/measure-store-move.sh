#!/usr/bin/env bash
# Prints what epistem check reports about a record that was copied from the store of one
# repository into the store of another and not rewritten. The record
# epistem/store-move-unreported.md quotes the output.
#
# Usage: scripts/measure-store-move.sh
#
# Runs the epistem on PATH. Both repositories are made under one temporary directory,
# which is removed on exit. git's global and system configuration are not read.
set -Eeuo pipefail

while IFS= read -r name; do
    unset "$name"
done < <(git rev-parse --local-env-vars)
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1

work=$(mktemp -d "${TMPDIR:-/tmp}/epistem-measure.XXXXXX")
trap 'rm -rf "$work"' EXIT

for repo in from to; do
    git init --quiet --initial-branch=main "$work/$repo"
    mkdir "$work/$repo/epistem"
    printf 'The %s repository.\n' "$repo" > "$work/$repo/README.md"
done
printf 'LIMIT = 50\n' > "$work/from/limits.py"
printf '#!/bin/sh\necho 7\n' > "$work/from/probe.sh"
chmod +x "$work/from/probe.sh"
git -C "$work/from" add README.md limits.py probe.sh
git -C "$work/to" add README.md
cd "$work/from"

new_record() {
    epistem new "$1" --topic "$1" --confidence low --recheck 'Read it.' --claim "$2" > /dev/null
}

# Copies a record to the other store and prints the findings of the check there.
copied() {
    local label=$1 id=$2 findings
    cp "epistem/$id.md" "$work/to/epistem/"
    epistem --root "$work/to" index > /dev/null
    findings=$(epistem --root "$work/to" check || true)
    printf '%s:\n%s\n' "$label" "$findings" | sed '2,$s/^/  /'
    rm "$work/to/epistem/$id.md"
}

epistem --version

new_record premise 'A premise that is not copied.'

# The name comes first in the string, where epistem check takes it for data in this file.
new_record pointer 'epistem/premise.md gives the limit.'
copied 'text that points to a record that was not copied' pointer

new_record relative 'The probe prints 7.'
./probe.sh | epistem stem add relative command run=./probe.sh > /dev/null
copied 'a run that names a script of the old repository' relative

new_record absent 'The README does not state the limit.'
epistem stem add absent source path=README.md absent=LIMIT > /dev/null
copied 'an absent= stem whose path the new repository has too' absent

new_record quoted 'The limit is 50.'
epistem stem add quoted source path=limits.py lines=1 > /dev/null
copied 'a quote whose path the new repository does not have' quoted

new_record inference 'The limit follows from the premise.'
epistem stem add inference record id=premise > /dev/null
copied 'a record stem whose premise was not copied' inference
