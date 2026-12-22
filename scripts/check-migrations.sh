#!/bin/sh
# Lint for migrations newer than the baseline (ADR 0027, docs/operations/upgrades.md). It reads text, it is not an SQL parser:
# it can miss things and can be over-cautious. A line `-- atlas:contract-ok <reason>` in the file acknowledges a flagged change.
#   scripts/check-migrations.sh [migrations-dir]      default: database/migrations (needs its .baseline file)
set -eu
DIR=${1:-$(cd "$(dirname "$0")/.." && pwd)/database/migrations}
BASE=$(tr -d ' \n' < "$DIR/.baseline")
case $BASE in ''|*[!0-9]*) echo "check-migrations: $DIR/.baseline must hold one number" >&2; exit 2 ;; esac
bad=0 n=0
for f in "$DIR"/*.sql; do
  [ -e "$f" ] || continue
  name=$(basename "$f")
  num=$(printf '%s' "$name" | sed 's/^0*\([0-9][0-9]*\).*/\1/')
  [ "$num" -gt "$BASE" ] || continue
  n=$((n + 1))
  if grep -q '^-- atlas:contract-ok [^ ]' "$f"; then continue; fi
  # Comments out, one statement per record, lower case; prints one line per problem found.
  found=$(sed 's/--.*$//' "$f" | tr 'A-Z' 'a-z' | awk -v RS=';' '
    { s = $0; gsub(/[ \t\r\n]+/, " ", s); stmts[++k] = s }
    s ~ /(^| )update / { backfill = 1 }
    s ~ /create table / { t = s; sub(/.*create table (if not exists )?/, "", t); sub(/[ (].*/, "", t); made[t] = 1 }
    END {
      for (i = 1; i <= k; i++) { s = stmts[i]
        if (s ~ /(^| )drop table /)   print "DROP TABLE removes data the previous release still reads"
        if (s ~ /drop column /)       print "DROP COLUMN breaks the previous release while it still runs"
        if (s ~ /(^| )rename /)       print "RENAME breaks the previous release (it uses the old name); add the new name, migrate, drop the old one in a later release"
        if (s ~ /alter column [a-z_0-9"]+ (set data )?type /) print "ALTER COLUMN TYPE rewrites the table under a lock and may break the previous release"
        if (s ~ /set not null/ && s !~ /default/ && !backfill) print "SET NOT NULL with no DEFAULT and no UPDATE backfill in this file fails on existing rows and breaks the previous release"
        if (s ~ /create (unique )?index /) {
          t = s; sub(/.* on (only )?/, "", t); sub(/[ (].*/, "", t)
          if (!(t in made)) print "CREATE INDEX on existing table " t " blocks writes while it builds, and CONCURRENTLY cannot run inside a migration transaction; index it in the migration that creates the table, or check the table is small and acknowledge"
        }
      }
    }')
  if grep -qi 'no-transaction' "$f"; then found="$found
a no-transaction migration loses all-or-nothing: a failure part-way leaves it half applied"; fi
  if [ -n "$found" ]; then
    bad=$((bad + 1))
    printf '%s\n' "$found" | sort -u | while IFS= read -r line; do [ -z "$line" ] || echo "$name: $line"; done
    echo "  -> expand/contract: see docs/operations/upgrades.md. If it is safe on purpose, add to $name the line:  -- atlas:contract-ok <why>"
  fi
done
if [ $bad -gt 0 ]; then echo "check-migrations: $bad of $n migration(s) newer than baseline $BASE need attention" >&2; exit 1; fi
echo "check-migrations: $n migration(s) newer than baseline $BASE ok"
