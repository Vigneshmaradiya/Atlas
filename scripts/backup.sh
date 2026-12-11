#!/bin/sh
# Dumps both databases (business data and sign-in users) of the self-host stack to dated files.
#   ./scripts/backup.sh [directory]      default: ./backups. Keep the files AND deploy/.env somewhere off this machine.
# Cron example (daily 02:30):  30 2 * * * /path/to/atlas/scripts/backup.sh /var/backups/atlas
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT=${1:-$ROOT/backups}
STAMP=$(date +%F-%H%M%S)
mkdir -p "$OUT" && chmod 700 "$OUT"
c() { docker compose -f "$ROOT/deploy/docker-compose.yml" "$@"; }
for db in atlas keycloak; do
  # -Fc: compressed custom format, restorable with pg_restore. Written to a temp name so a failed dump leaves no half file.
  c exec -T postgres pg_dump -U atlas -Fc "$db" > "$OUT/$db-$STAMP.dump.partial"
  mv "$OUT/$db-$STAMP.dump.partial" "$OUT/$db-$STAMP.dump"
  echo "wrote $OUT/$db-$STAMP.dump"
done
