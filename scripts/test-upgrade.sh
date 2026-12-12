#!/bin/sh
# Rehearses an upgrade in a scratch database: schema and seed data as they were at <base-ref>, then THIS checkout's
# `atlas-api migrate`, then the API started against the result (ADR 0053). Part of docs/operations/release-checklist.md.
#   scripts/test-upgrade.sh <base-git-ref>        e.g. the previous release tag
# Needs: git, cargo, openssl, sqlx-cli (as scripts/seed-dev.sh), and the dev Postgres (docker compose up -d) reachable at
# ATLAS_TEST_PG_URL (default postgres://atlas:atlas_dev@localhost:5432: server only, no database name). Uses psql if installed,
# else `docker exec` into the container that publishes port 5432. Creates and drops its own database; touches no other.
set -eu
REF=${1:?usage: test-upgrade.sh <base-git-ref>}
ROOT=$(cd "$(dirname "$0")/.." && pwd)
SERVER=${ATLAS_TEST_PG_URL:-postgres://atlas:atlas_dev@localhost:5432}
DB=atlas_upgrade_test_$$
PATH="$HOME/.cargo/bin:$PATH"
command -v sqlx >/dev/null 2>&1 || { echo "sqlx-cli is required: cargo install sqlx-cli --no-default-features --features postgres,rustls" >&2; exit 1; }
git -C "$ROOT" rev-parse --verify --quiet "$REF^{commit}" >/dev/null || { echo "unknown git ref: $REF" >&2; exit 1; }

if command -v psql >/dev/null 2>&1; then
  psql_db() { psql "$SERVER/$1" -v ON_ERROR_STOP=1 -q -At; }
else
  CT=$(docker ps --filter publish=5432 --format '{{.Names}}' | head -1)
  [ -n "$CT" ] || { echo "no psql, and no running container publishes port 5432 (docker compose up -d)" >&2; exit 1; }
  psql_db() { docker exec -i "$CT" psql -U atlas -d "$1" -v ON_ERROR_STOP=1 -q -At; }
fi
tmp=$(mktemp -d); API_PID=""
cleanup() {
  [ -z "$API_PID" ] || kill "$API_PID" 2>/dev/null || true
  echo "DROP DATABASE IF EXISTS $DB WITH (FORCE)" | psql_db postgres >/dev/null 2>&1 || true
  rm -rf "$tmp"
}
trap cleanup EXIT
say() { printf '\n== %s\n' "$*"; }

say "Base $REF: schema and seed data as they were then"
git -C "$ROOT" archive "$REF" database/migrations database/seeds | tar -x -C "$tmp"
BASE_MAX=$(ls "$tmp/database/migrations" | sed -n 's/^\([0-9]*\)_.*sql$/\1/p' | sort -n | tail -1)
echo "CREATE DATABASE $DB" | psql_db postgres
URL=$SERVER/$DB
sqlx migrate run --database-url "$URL" --source "$tmp/database/migrations" | tail -1
psql_db "$DB" < "$tmp/database/seeds/dev.sql" >/dev/null
count() { echo "SELECT (SELECT count(*) FROM tenants) || ' tenants, ' || (SELECT count(*) FROM users) || ' users, ' || (SELECT count(*) FROM companies) || ' companies'" | psql_db "$DB"; }
BEFORE=$(count)
echo "Base schema $BASE_MAX; seeded: $BEFORE"

say "This checkout: atlas-api migrate"
cd "$ROOT"
cargo build -q -p atlas-api
BIN=${CARGO_TARGET_DIR:-$ROOT/target}/debug/atlas-api
start=$(date +%s)
DATABASE_URL=$URL "$BIN" migrate
echo "(migrate took $(( $(date +%s) - start )) s wall clock)"
AFTER=$(count)
[ "$BEFORE" = "$AFTER" ] || { echo "FAIL: data changed across the migration: before [$BEFORE] after [$AFTER]" >&2; exit 1; }
echo "Data intact: $AFTER"
# A second run must find nothing to do.
DATABASE_URL=$URL "$BIN" migrate | tail -1

say "Starting the API against the migrated database"
openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out "$tmp/key.pem" 2>/dev/null
PORT=$(( 20000 + $$ % 20000 ))
DATABASE_URL=$URL ATLAS_AUTO_MIGRATE=false ATLAS_PUBLIC_URL=http://localhost:5173 ATLAS_SIGNING_KEY_FILE="$tmp/key.pem" \
  ATLAS_API_ADDR=127.0.0.1:$PORT "$BIN" > "$tmp/api.log" 2>&1 &
API_PID=$!
i=0
until curl -fsS "http://127.0.0.1:$PORT/readyz" > "$tmp/readyz.json" 2>/dev/null; do
  i=$((i + 1)); kill -0 "$API_PID" 2>/dev/null && [ $i -lt 60 ] || { echo "FAIL: the API did not become ready"; tail -20 "$tmp/api.log"; exit 1; }
  sleep 0.5
done
VER=$(curl -fsS "http://127.0.0.1:$PORT/version")
echo "/readyz: $(cat "$tmp/readyz.json" | cut -c1-120)"
echo "/version: $VER"
HEAD_MAX=$(ls "$ROOT/database/migrations" | sed -n 's/^\([0-9]*\)_.*sql$/\1/p' | sort -n | tail -1)
case $VER in *"\"schema_version\":$(echo "$HEAD_MAX" | sed "s/^0*//")"*) ;; *) echo "FAIL: schema_version is not $HEAD_MAX"; exit 1 ;; esac
say "OK: $REF (schema $BASE_MAX) upgrades to this checkout (schema $HEAD_MAX), data intact, API ready"
