#!/bin/sh
# Runs the browser tests against a throwaway database (atlas_e2e), so they never write into the dev data.
# The web server only proxies to the API on :3000, so for the run that API points at atlas_e2e; the dev API is put back after.
# Needs the dev stack up (`docker compose up -d`, `npm run dev` on :5173). Extra arguments go to Playwright.
#
# Sign-in: native by default (ADR 0046): the API runs with Atlas's own sign-in, a throwaway signing key and the dev users
# alice, bob and carol seeded with their dev passwords (database/seeds/dev-native.sql). E2E_IDENTITY=keycloak runs the old
# Keycloak flow instead (needs the dev Keycloak). E2E_BASE_URL (default http://localhost:5173) is the address the browser uses;
# it is also the token issuer, so set it when the web server is on another port.
set -e
cd "$(dirname "$0")/.."
set -a; . ./.env; set +a
PATH="$HOME/.cargo/bin:$PATH"
DEV_URL="$DATABASE_URL"
E2E_URL="${DEV_URL%/*}/atlas_e2e"
LOG="${TMPDIR:-/tmp}/atlas-e2e-api.log"
IDENTITY="${E2E_IDENTITY:-native}"
PUBLIC_URL="${E2E_BASE_URL:-http://localhost:5173}"
psql_e2e() { docker compose exec -T postgres psql -U atlas -v ON_ERROR_STOP=1 -q "$@"; }

cargo build -p atlas-api
psql_e2e -d atlas -c "DROP DATABASE IF EXISTS atlas_e2e WITH (FORCE)" -c "CREATE DATABASE atlas_e2e"
sqlx migrate run --database-url "$E2E_URL" --source database/migrations
psql_e2e -d atlas_e2e < database/seeds/dev.sql
if [ "$IDENTITY" = native ]; then
  psql_e2e -d atlas_e2e -v "issuer=$PUBLIC_URL" < database/seeds/dev-native.sql
  # A throwaway signing key for this run only (never reused, never committed).
  KEY="${TMPDIR:-/tmp}/atlas-e2e-signing-$$.pem"
  openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out "$KEY" 2>/dev/null
  chmod 600 "$KEY"
fi

# Remember exactly how the running API was started (binary and directory), so it is put back as it was: it may belong to
# another checkout, and a different build would apply this branch's migrations to the dev database.
OLD_PID=$(pgrep -f target/debug/atlas-api | head -1 || true)
OLD_BIN="" OLD_DIR=""
if [ -n "$OLD_PID" ]; then
  OLD_BIN=$(ps -o command= -p "$OLD_PID" | awk '{print $1}')
  OLD_DIR=$(lsof -a -p "$OLD_PID" -d cwd -Fn 2>/dev/null | sed -n 's/^n//p')
fi
restore() {
  pkill -f target/debug/atlas-api || true
  [ -z "${KEY:-}" ] || rm -f "$KEY"
  if [ -n "$OLD_BIN" ]; then (cd "$OLD_DIR" && DATABASE_URL="$DEV_URL" nohup "$OLD_BIN" >"$LOG.dev" 2>&1 &) ; fi
}
trap restore EXIT INT TERM

pkill -f target/debug/atlas-api || true
sleep 1
if [ "$IDENTITY" = native ]; then
  # ATLAS_BASE_DOMAIN=localhost and open sign-up: the organisations spec signs up and uses http://<slug>.localhost:5173 (ADR 0047).
  DATABASE_URL="$E2E_URL" ATLAS_IDENTITY=native ATLAS_PUBLIC_URL="$PUBLIC_URL" ATLAS_SIGNING_KEY_FILE="$KEY" \
    ATLAS_RATE_LIMIT_PER_MIN=0 ATLAS_BASE_DOMAIN=localhost ATLAS_SIGNUP=open ATLAS_SIGNUP_LIMIT_PER_DAY=1000 \
    nohup ./target/debug/atlas-api >"$LOG" 2>&1 &
else
  DATABASE_URL="$E2E_URL" ATLAS_IDENTITY=keycloak nohup ./target/debug/atlas-api >"$LOG" 2>&1 &
fi
for _ in $(seq 1 30); do curl -sf localhost:3000/health >/dev/null && break; sleep 1; done
curl -sf localhost:3000/health >/dev/null || { echo "API did not start, see $LOG"; exit 1; }

export E2E_IDENTITY="$IDENTITY"
# A freshly started API and a cold Next dev server make the first sign-ins slow enough to time out: one throwaway spec
# warms both (its result is ignored; it adds a few rows to atlas_e2e, which is rebuilt every run anyway).
(cd apps/web && npx playwright test e2e/account.spec.ts >/dev/null 2>&1 || true)
(cd apps/web && npx playwright test "$@")
