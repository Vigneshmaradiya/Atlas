#!/bin/sh
# Runs the browser tests against a throwaway database (atlas_e2e), so they never write into the dev data.
# The web server only proxies to the API on :3000, so for the run that API points at atlas_e2e; the dev API is put back after.
# Needs the dev stack up (`docker compose up -d`, `npm run dev` on :5173). Extra arguments go to Playwright.
set -e
cd "$(dirname "$0")/.."
set -a; . ./.env; set +a
PATH="$HOME/.cargo/bin:$PATH"
DEV_URL="$DATABASE_URL"
E2E_URL="${DEV_URL%/*}/atlas_e2e"
LOG="${TMPDIR:-/tmp}/atlas-e2e-api.log"
psql_e2e() { docker compose exec -T postgres psql -U atlas -v ON_ERROR_STOP=1 -q "$@"; }

cargo build -p atlas-api
psql_e2e -d atlas -c "DROP DATABASE IF EXISTS atlas_e2e WITH (FORCE)" -c "CREATE DATABASE atlas_e2e"
sqlx migrate run --database-url "$E2E_URL" --source database/migrations
psql_e2e -d atlas_e2e < database/seeds/dev.sql

was_running=false; pgrep -f target/debug/atlas-api >/dev/null && was_running=true
restore() {
  pkill -f target/debug/atlas-api || true
  if $was_running; then DATABASE_URL="$DEV_URL" nohup ./target/debug/atlas-api >"$LOG.dev" 2>&1 & fi
}
trap restore EXIT INT TERM

pkill -f target/debug/atlas-api || true
sleep 1
DATABASE_URL="$E2E_URL" nohup ./target/debug/atlas-api >"$LOG" 2>&1 &
for _ in $(seq 1 30); do curl -sf localhost:3000/health >/dev/null && break; sleep 1; done
curl -sf localhost:3000/health >/dev/null || { echo "API did not start, see $LOG"; exit 1; }

# A freshly started API and a cold Next dev server make the first sign-ins slow enough to time out: one throwaway spec
# warms both (its result is ignored; it adds a few rows to atlas_e2e, which is rebuilt every run anyway).
(cd apps/web && npx playwright test e2e/account.spec.ts >/dev/null 2>&1 || true)
(cd apps/web && npx playwright test "$@")
