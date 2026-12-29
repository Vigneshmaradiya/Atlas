#!/usr/bin/env bash
# Turns docs/community/starter-issues.md into GitHub issues, one `gh issue create` per "## N. Title" section.
#   scripts/create-starter-issues.sh            dry run: prints the commands, writes the issue bodies to a folder, creates nothing, needs no login
#   scripts/create-starter-issues.sh --apply    creates the issues (needs `gh auth login`; the labels must exist: run scripts/github-setup.sh --apply first)
# Environment: REPO (default Vigneshmaradiya/atlas), OUT (folder for the bodies: must not exist or be empty; default a new temporary folder).
# Running it twice creates duplicates: GitHub does not deduplicate. Create them once, when the repository is public and you can answer them.
set -euo pipefail
cd "$(dirname "$0")/.."
REPO="${REPO:-Vigneshmaradiya/atlas}"
SRC=docs/community/starter-issues.md
case "${1:-}" in ""|--apply) ;; *) echo "usage: $0 [--apply]" >&2; exit 2 ;; esac
APPLY=0; [ "${1:-}" = "--apply" ] && APPLY=1
[ "$APPLY" = 0 ] || command -v gh >/dev/null || { echo "gh (GitHub CLI) is not installed" >&2; exit 1; }

# The bodies go to a fresh folder. This script never deletes anything: a given OUT must not exist yet or must be an empty folder.
if [ -n "${OUT:-}" ]; then
  if [ -e "$OUT" ] && { [ ! -d "$OUT" ] || [ -n "$(ls -A "$OUT")" ]; }; then echo "OUT=$OUT exists and is not an empty folder; choose another path" >&2; exit 1; fi
  mkdir -p "$OUT"
else
  OUT=$(mktemp -d "${TMPDIR:-/tmp}/atlas-starter-issues.XXXXXX")
fi
# Split into NN.title (title) / NN.labels / NN.md (body: the Size line and everything after it, up to the next heading).
awk -v out="$OUT" '
  /^## [0-9]+\. / { n = $2; sub(/\./, "", n); n = sprintf("%02d", n); t = $0; sub(/^## [0-9]+\. /, "", t); print t > (out "/" n ".title"); inbody = 0; next }
  n == "" { next }
  /^Labels: / { l = $0; sub(/^Labels: /, "", l); print l > (out "/" n ".labels"); next }
  /^Size: / { inbody = 1 }
  inbody { print > (out "/" n ".md") }
' "$SRC"

count=0
for t in "$OUT"/*.title; do
  id=$(basename "$t" .title)
  [ -s "$OUT/$id.md" ] && [ -s "$OUT/$id.labels" ] || { echo "issue $id in $SRC has no Labels: or Size: line" >&2; exit 1; }
  title=$(cat "$t")
  args=(issue create --repo "$REPO" --title "$title" --body-file "$OUT/$id.md")
  IFS=',' read -r -a labs < "$OUT/$id.labels"
  for l in "${labs[@]}"; do l="${l#"${l%%[![:space:]]*}"}"; args+=(--label "${l%"${l##*[![:space:]]}"}"); done
  printf '+'; printf ' %q' gh "${args[@]}"; printf '\n'
  if [ "$APPLY" = 1 ]; then gh "${args[@]}"; fi
  count=$((count + 1))
done
if [ "$APPLY" = 1 ]; then echo "created $count issues"; else echo "# dry run: $count issues, nothing created. Bodies are in $OUT. Add --apply to create them."; fi
