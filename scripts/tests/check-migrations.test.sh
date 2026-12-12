#!/bin/sh
# Runs check-migrations.sh over each fixture on its own: *_ok_* (and anything else) must pass, *_bad_* must fail with a finding.
# The baseline is 1, so 0001_* is "old" and never checked.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
fail=0
for f in "$HERE"/fixtures/*.sql; do
  name=$(basename "$f"); rm -f "$tmp"/*.sql; echo 1 > "$tmp/.baseline"; cp "$f" "$tmp/"
  if out=$("$HERE/../check-migrations.sh" "$tmp" 2>&1); then rc=0; else rc=$?; fi
  case $name in
    *_bad_*) if [ $rc = 1 ] && printf '%s' "$out" | grep -q "$name:"; then :; else echo "FAIL $name: expected a finding, got rc=$rc: $out"; fail=1; fi ;;
    *) [ $rc = 0 ] || { echo "FAIL $name: expected ok, got rc=$rc: $out"; fail=1; } ;;
  esac
done
[ $fail = 0 ] && echo "check-migrations fixtures: all behave as expected"
exit $fail
