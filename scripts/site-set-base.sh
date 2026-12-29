#!/usr/bin/env bash
# Replaces the placeholder site address in site/ with the real one (canonical links, Open Graph, JSON-LD, sitemap, robots.txt, the 404 page).
#   scripts/site-set-base.sh https://atlas.example.org            dry run: lists the files that would change
#   scripts/site-set-base.sh https://atlas.example.org --apply    rewrites them
# Give the address with no trailing slash and no path unless the site lives under one (GitHub Pages project sites do: https://owner.github.io/atlas).
set -euo pipefail
cd "$(dirname "$0")/.."
OLD="https://vigneshmaradiya.github.io/atlas"
NEW="${1:-}"; APPLY="${2:-}"
case "$NEW" in https://*) ;; *) echo "usage: $0 https://your.address [--apply]" >&2; exit 2 ;; esac
case "$NEW" in */) echo "no trailing slash please: $NEW" >&2; exit 2 ;; esac
case "$NEW" in *[[:space:]]*) echo "the address must not contain spaces" >&2; exit 2 ;; esac
files=$(grep -rlF "$OLD" site || true)
[ -n "$files" ] || { echo "nothing to change: $OLD does not appear in site/"; exit 0; }
if [ "$APPLY" != "--apply" ]; then
  echo "dry run. These files mention $OLD:"; echo "$files"; echo "Run again with --apply to rewrite them to $NEW."; exit 0
fi
# sed needs \ & and the # delimiter escaped in the replacement, and the dots escaped in the pattern.
old_re=$(printf '%s' "$OLD" | sed -e 's/[][\.*^$#]/\\&/g')
new_re=$(printf '%s' "$NEW" | sed -e 's/[\&#]/\\&/g')
for f in $files; do sed -i.bak "s#${old_re}#${new_re}#g" "$f" && rm -f "$f.bak"; done
echo "rewrote $(echo "$files" | wc -l | tr -d ' ') files in site/ to $NEW."
echo "Still to do by hand (this script does not touch them):"
echo "  - OLD in this script, and the HOMEPAGE default in scripts/github-setup.sh (or pass HOMEPAGE=$NEW/)"
echo "  - the address quoted in docs/community/github-profile.md and docs/decisions/0044-static-public-site.md"
echo "  - the repository's website field on GitHub (scripts/github-setup.sh --apply sets it)"
echo "  - then run: node scripts/check-site.mjs"
