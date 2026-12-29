#!/usr/bin/env bash
# Tests scripts/github-setup.sh: the default is a dry run that never calls gh, it never mentions visibility, --apply is required to run anything,
# the description fits GitHub's limit, and docs/community/github-profile.md quotes the same description and topics.
set -euo pipefail
cd "$(dirname "$0")/../.."
fail() { echo "FAIL: $*" >&2; exit 1; }
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
printf '#!/bin/sh\necho "gh was called: $*" >> "%s/calls"\n' "$tmp" > "$tmp/gh"; chmod +x "$tmp/gh"

out=$(PATH="$tmp:$PATH" scripts/github-setup.sh)
[ ! -e "$tmp/calls" ] || fail "dry run called gh"
grep -q 'gh repo edit' <<< "$out" || fail "dry run does not print the repo edit command"
grep -q 'gh label create' <<< "$out" || fail "dry run does not print label commands"
cmds=$(grep -v '^#' <<< "$out")
if grep -qiE 'visibility|\bpublic\b|\bprivate\b' <<< "$cmds"; then fail "a printed command touches visibility"; fi
grep -qE -- '--visibility|accept-visibility|gh repo (edit|create).*(public|private)' scripts/github-setup.sh && fail "script contains a visibility change"
scripts/github-setup.sh --bogus >/dev/null 2>&1 && fail "unknown option accepted"

# --apply without HOMEPAGE must refuse (placeholder address) and call nothing
if PATH="$tmp:$PATH" scripts/github-setup.sh --apply >/dev/null 2>&1; then fail "--apply accepted the placeholder homepage"; fi
[ ! -e "$tmp/calls" ] || fail "refused --apply still called gh"
# with HOMEPAGE given it runs and passes the address on
HOMEPAGE=https://example.org/ PATH="$tmp:$PATH" scripts/github-setup.sh --apply >/dev/null 2>&1
grep -q 'gh was called: repo edit' "$tmp/calls" || fail "--apply did not run gh repo edit"
grep -q -- '--homepage https://example.org/' "$tmp/calls" || fail "--apply did not pass HOMEPAGE"
grep -q -- '--force' "$tmp/calls" || fail "label commands lost --force (the script warns about it)"
# the explicit flag also allows the placeholder
rm -f "$tmp/calls"
PATH="$tmp:$PATH" scripts/github-setup.sh --apply --yes-placeholder-homepage >/dev/null 2>&1
grep -q 'gh was called: repo edit' "$tmp/calls" || fail "--yes-placeholder-homepage did not allow --apply"

desc=$(sed -n 's/^DESC="\(.*\)"$/\1/p' scripts/github-setup.sh)
[ "${#desc}" -le 350 ] || fail "description is ${#desc} characters"
grep -qF "$desc" docs/community/github-profile.md || fail "github-profile.md does not quote the script's description"
topics=$(sed -n 's/^TOPICS="\(.*\)"$/\1/p' scripts/github-setup.sh)
for t in $topics; do grep -q "\`$t\`" docs/community/github-profile.md || fail "topic $t missing from github-profile.md"; done
echo "github-setup tests passed"
