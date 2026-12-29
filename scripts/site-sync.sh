#!/usr/bin/env bash
# Copies llms.txt and llms-full.txt from the repository root into site/, turning repository-relative links into absolute GitHub links
# (the site is served away from the repository tree, so a relative README.md would 404). scripts/check-site.mjs fails when site/ is out of date;
# it calls this with a temporary folder, so checking never rewrites files.
#   scripts/site-sync.sh           writes site/llms.txt and site/llms-full.txt
#   scripts/site-sync.sh DIR       writes them into DIR instead (it must exist)
set -euo pipefail
cd "$(dirname "$0")/.."
DEST="${1:-site}"
[ -d "$DEST" ] || { echo "site-sync: $DEST is not a folder" >&2; exit 1; }
BLOB="https://github.com/Vigneshmaradiya/atlas/blob/main"
# Markdown links like ](docs/x.md) become ](BLOB/docs/x.md); llms-full.txt is a sibling file on the site and stays relative.
sed -E "s#\]\((\./)?([A-Za-z0-9_./-]+)\)#](${BLOB}/\2)#g; s#\]\(${BLOB}/llms-full\.txt\)#](llms-full.txt)#g" llms.txt > "$DEST/llms.txt"
cp llms-full.txt "$DEST/llms-full.txt"
echo "$DEST/llms.txt and $DEST/llms-full.txt updated"
