#!/usr/bin/env bash
# Sets the GitHub repository's public profile from one place: description, homepage, topics, Issues and Discussions, and the label set.
# It DOES NOT change visibility (public or private); that is the owner's separate decision (docs/operations/going-public.md).
#   scripts/github-setup.sh            dry run: prints the gh commands, runs nothing, needs no login
#   HOMEPAGE=https://your.site/ scripts/github-setup.sh --apply    runs them (needs `gh auth login` with admin rights on the repository)
# Environment: REPO (default Vigneshmaradiya/atlas), HOMEPAGE (default: the placeholder site address from site/). --apply refuses to use the
# placeholder unless you pass --yes-placeholder-homepage. Labels are created with --force: existing labels of the same name are overwritten.
# The same text is recorded in docs/community/github-profile.md; scripts/tests/github-setup.test.sh checks they agree.
set -euo pipefail
REPO="${REPO:-Vigneshmaradiya/atlas}"
HOMEPAGE_GIVEN="${HOMEPAGE:-}"
HOMEPAGE="${HOMEPAGE:-https://vigneshmaradiya.github.io/atlas/}"
DESC="Open-source, self-hosted ERP: purchasing, stock, sales, finance, controlling and manufacturing on one auditable record. Rust (Axum, SQLx) API, PostgreSQL row-level security, React web app. Early stage. Apache-2.0."
TOPICS="erp open-source-erp self-hosted rust axum sqlx postgresql multi-tenant row-level-security inventory-management accounting procurement manufacturing business-software docker-compose nextjs react typescript"
# name|colour|description
LABELS='good first issue|7057ff|Small, well-scoped, a good first contribution
help wanted|008672|Maintainers would welcome a pull request
question|d876e3|A question about using or understanding Atlas
type: bug|d73a4a|Something is wrong or behaves unexpectedly
type: feature|a2eeef|A new capability or change
type: docs|0075ca|Documentation only
type: test|bfd4f2|Tests only
type: design|fef2c0|A design or decision to settle before code
type: chore|ededed|Maintenance with no behaviour change
area: web|c5def5|The web app (apps/web)
area: api|c5def5|The API and domain crates
security|b60205|Security related (report vulnerabilities privately first)
breaking|e99695|A breaking change
skip-changelog|ffffff|Left out of generated release notes'

APPLY=0; PLACEHOLDER_OK=0
for a in "$@"; do
  case "$a" in
    --apply) APPLY=1 ;;
    --yes-placeholder-homepage) PLACEHOLDER_OK=1 ;;
    *) echo "usage: $0 [--apply [--yes-placeholder-homepage]]" >&2; exit 2 ;;
  esac
done
# HOMEPAGE not given means the website field would be the guessed GitHub Pages address, which may be wrong: make the owner say so.
if [ "$APPLY" = 1 ] && [ -z "${HOMEPAGE_GIVEN:-}" ] && [ "$PLACEHOLDER_OK" = 0 ]; then
  echo "HOMEPAGE is not set, so the website field would be the placeholder $HOMEPAGE" >&2
  echo "Set the real address first (HOMEPAGE=https://... $0 --apply), or pass --yes-placeholder-homepage to use the placeholder anyway." >&2
  exit 1
fi
[ "${#DESC}" -le 350 ] || { echo "description is ${#DESC} characters; GitHub allows 350" >&2; exit 1; }
n=$(echo "$TOPICS" | wc -w | tr -d ' ')
[ "$n" -le 20 ] || { echo "$n topics; GitHub allows 20" >&2; exit 1; }

run() { # print the command; run it only with --apply
  printf '+'; printf ' %q' "$@"; printf '\n'
  [ "$APPLY" = 1 ] && "$@"
  return 0
}
[ "$APPLY" = 1 ] || echo "# dry run: nothing is changed. Add --apply to run these. Visibility is never touched by this script."
echo "# note: labels are created with --force, so an existing label with the same name gets this colour and description (issues keep their labels)." >&2
[ "$APPLY" = 0 ] || command -v gh >/dev/null || { echo "gh (GitHub CLI) is not installed" >&2; exit 1; }

args=(repo edit "$REPO" --description "$DESC" --homepage "$HOMEPAGE" --enable-issues --enable-discussions)
for t in $TOPICS; do args+=(--add-topic "$t"); done
run gh "${args[@]}"
while IFS='|' read -r name color desc; do
  run gh label create "$name" --repo "$REPO" --color "$color" --description "$desc" --force
done <<< "$LABELS"
[ "$APPLY" = 1 ] && echo "done. Next: upload docs/assets/social-preview.png (Settings > General > Social preview), see docs/community/github-profile.md" || true
