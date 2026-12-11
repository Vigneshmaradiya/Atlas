#!/bin/sh
# Restores a dump made by backup.sh, REPLACING the current database of the same name.
#   ./scripts/restore.sh backups/atlas-2026-12-11-023000.dump       (also keycloak-*.dump for the users)
# Asks you to type the database name to confirm. Test on a spare machine before you need it.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
[ $# -eq 1 ] && [ -f "$1" ] || { echo "usage: restore.sh <atlas-*.dump | keycloak-*.dump>" >&2; exit 2; }
FILE=$1
DB=$(basename "$FILE" | cut -d- -f1)
case $DB in atlas|keycloak) ;; *) echo "file name must start with atlas- or keycloak- (as backup.sh writes it)" >&2; exit 2 ;; esac
c() { docker compose -f "$ROOT/deploy/docker-compose.yml" "$@"; }
printf 'This DELETES the current "%s" database and loads %s.\nType the database name (%s) to continue: ' "$DB" "$FILE" "$DB"
read -r answer
[ "$answer" = "$DB" ] || { echo "cancelled"; exit 1; }
c up -d postgres
c stop api worker web keycloak caddy
c exec -T postgres psql -U atlas -d postgres -v ON_ERROR_STOP=1 -c "DROP DATABASE IF EXISTS $DB WITH (FORCE)" -c "CREATE DATABASE $DB OWNER atlas"
c exec -T postgres pg_restore -U atlas -d "$DB" --no-owner < "$FILE"
c up -d --wait --wait-timeout 600
echo "restored $DB from $FILE"
