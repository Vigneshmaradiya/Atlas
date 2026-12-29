#!/bin/sh
# Assembles a folder you can push to a Hugging Face Space (ADR 0045, docs/deploy/hugging-face-space.md). Copies the tracked files of this
# checkout, puts the all-in-one Dockerfile at the root and the Space's README (with its settings header) in place of the project README.
# It never pushes anything and never creates a Space: you do that.
# Usage: ./scripts/make-space.sh <new-or-empty-folder>
set -eu
[ $# -eq 1 ] || { echo "usage: make-space.sh <new-or-empty-folder>" >&2; exit 2; }
OUT=$1
cd "$(dirname "$0")/.."
mkdir -p "$OUT"
[ -z "$(ls -A "$OUT")" ] || { echo "make-space: $OUT is not empty" >&2; exit 1; }
git ls-files -z | tar --null -T - -cf - | tar -xf - -C "$OUT"
# This file names the owner's personal e-mail address (the going-public audit); a public Space must not carry it. The build does not read it.
rm -f "$OUT/docs/operations/going-public.md"
cp deploy/hf-space/Dockerfile "$OUT/Dockerfile"
cp deploy/hf-space/SPACE_README.md "$OUT/README.md"
echo "Space folder ready: $OUT ($(du -sh "$OUT" | cut -f1)). Nothing was pushed. Next: docs/deploy/hugging-face-space.md"
