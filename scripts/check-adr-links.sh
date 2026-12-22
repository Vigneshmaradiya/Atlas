#!/usr/bin/env bash
# Every reference to a decision record must resolve: a path or link to docs/decisions/NNNN-slug.md names a file that exists,
# and every "ADR NNNN" names a number that has a file whose heading starts "# NNNN". See docs/decisions/README.md.
# database/migrations is skipped: an applied migration must not change (sqlx checksums it), so its old "ADR NNNN" comments stay
# (translate them with docs/decisions/RENUMBERED.md). RENUMBERED.md itself lists old numbers on purpose and is skipped too.
set -euo pipefail
cd "$(dirname "$0")/.."
bad=0
nums=$(ls docs/decisions/[0-9]*.md | sed 's#.*/\([0-9]\{4\}\)-.*#\1#' | sort -u)
for f in docs/decisions/[0-9]*.md; do
  n=$(basename "$f" | cut -c1-4)
  head -1 "$f" | grep -q "^# $n\b" || { echo "heading of $f does not start with # $n"; bad=1; }
done
files=$(git ls-files | grep -vE '^(database/migrations/|docs/decisions/RENUMBERED.md|.*\.(jpg|png|lock|woff2|ico|svg)$|apps/web/package-lock.json)' || true)
while IFS= read -r f; do
  [ -f "$f" ] || continue
  { grep -oE '[0-9]{4}-[a-z0-9-]+\.md' "$f" 2>/dev/null || true; } | sort -u | while read -r p; do
    case "$f" in docs/decisions/*) ;; *) grep -q "decisions/$p" "$f" || continue ;; esac
    [ -f "docs/decisions/$p" ] || { echo "$f: missing docs/decisions/$p"; exit 1; }
  done || bad=1
  { grep -oE 'ADRs? ?-?[0-9]{4}' "$f" 2>/dev/null | grep -oE '[0-9]{4}' || true; } | sort -u | while read -r n; do
    # "Folded in from removed ADR NNNN" headings keep the old number of a removed record on purpose.
    grep -q "removed ADR $n" "$f" && ! echo "$nums" | grep -qx "$n" && continue
    echo "$nums" | grep -qx "$n" || { echo "$f: ADR $n has no file"; exit 1; }
  done || bad=1
done <<< "$files"
[ $bad -eq 0 ] && echo "OK: every decision reference resolves" || exit 1
