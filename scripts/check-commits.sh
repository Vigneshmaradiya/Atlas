#!/usr/bin/env bash
# DCO and Conventional Commit checks for the commits that are not on main yet. Used by the pre-push hook.
set -euo pipefail
base="${1:-origin/main}"
re='^(feat|fix|docs|refactor|test|perf|build|ci|chore|revert)(\([a-z0-9._/-]+\))?!?: .{3,}$'
fail=0
for sha in $(git rev-list "$base..HEAD"); do
  subject=$(git show -s --format=%s "$sha")
  case "$(git show -s --format=%an "$sha")" in *"[bot]"*) continue;; esac
  case "$subject" in Merge\ *) continue;; esac
  if ! git show -s --format=%B "$sha" | grep -Eq '^Signed-off-by: .+ <.+@.+>$'; then
    echo "No Signed-off-by on $sha ($subject). Use 'git commit -s' or 'git rebase --signoff $base'."; fail=1
  fi
  if ! printf '%s' "$subject" | grep -Eq "$re"; then
    echo "Not a Conventional Commit: $sha ($subject). Expected 'type(scope): summary'."; fail=1
  fi
done
exit $fail
