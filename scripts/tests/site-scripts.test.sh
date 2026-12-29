#!/usr/bin/env bash
# Tests scripts/site-set-base.sh (special characters in the new address are written literally, dry run changes nothing) and
# scripts/create-starter-issues.sh (dry run creates nothing, refuses a non-empty OUT and never deletes it). Works on temporary copies.
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$PWD
fail() { echo "FAIL: $*" >&2; exit 1; }
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT

# site-set-base on a copy of the repository's site/ and script
mkdir -p "$tmp/repo/scripts"; cp -R site "$tmp/repo/site"; cp scripts/site-set-base.sh "$tmp/repo/scripts/"
cd "$tmp/repo"
# The checked-in site already carries its real address; the script rewrites the placeholder, so put the placeholder back in this copy.
for f in $(grep -rlF 'https://vigneshmaradiya.github.io/Atlas' site); do
  sed 's|https://vigneshmaradiya.github.io/Atlas|https://vigneshmaradiya.github.io/atlas|g' "$f" > "$f.t" && mv "$f.t" "$f"
done
before=$(cat site/index.html)
bash scripts/site-set-base.sh 'https://a.example/x&y\z' >/dev/null
[ "$(cat site/index.html)" = "$before" ] || fail "dry run changed a file"
bash scripts/site-set-base.sh 'https://a.example/x&y\z' --apply >/dev/null
grep -qF 'rel="canonical" href="https://a.example/x&y\z/"' site/index.html || fail "special characters were not written literally"
grep -qF 'vigneshmaradiya.github.io' site/index.html && fail "old address still present in index.html"
bash scripts/site-set-base.sh 'http://insecure.example' >/dev/null 2>&1 && fail "non-https address accepted"
bash scripts/site-set-base.sh 'https://a.example/' >/dev/null 2>&1 && fail "trailing slash accepted"

# create-starter-issues: dry run, no gh, OUT safety
cd "$root"
printf '#!/bin/sh\necho called >> "%s/ghcalls"\n' "$tmp" > "$tmp/gh"; chmod +x "$tmp/gh"
out=$(PATH="$tmp:$PATH" OUT="$tmp/bodies" bash scripts/create-starter-issues.sh)
[ ! -e "$tmp/ghcalls" ] || fail "dry run called gh"
n=$(grep -c '^+ gh issue create' <<< "$out")
[ "$n" -ge 12 ] || fail "expected at least 12 issues, got $n"
[ -s "$tmp/bodies/01.md" ] || fail "body file missing"
mkdir "$tmp/precious"; echo keep > "$tmp/precious/file"
if OUT="$tmp/precious" bash scripts/create-starter-issues.sh >/dev/null 2>&1; then fail "a non-empty OUT was accepted"; fi
[ -f "$tmp/precious/file" ] || fail "a user-supplied folder was deleted"
echo "site-scripts tests passed"
