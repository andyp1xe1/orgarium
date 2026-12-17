#!/usr/bin/env bash
# Prints the release notes for the commits on main between two refs: the title of each
# pull request not labelled skip-changelog, one per line. Usage: release-notes.sh FROM TO
set -euo pipefail

from=$1
to=$2

git log --first-parent --format='%s' "$from..$to" | while IFS= read -r subject; do
    number=$(printf '%s\n' "$subject" | sed -nE \
        -e 's/^Merge pull request #([0-9]+) .*/\1/p' \
        -e 's/.*\(#([0-9]+)\)$/\1/p' | head -n 1)
    [ -n "$number" ] || continue
    gh pr view "$number" --json title,labels \
        --jq 'select(all(.labels[]; .name != "skip-changelog")) | "- " + .title'
done
