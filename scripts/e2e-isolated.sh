#!/bin/sh
# Runs the browser tests against a throwaway database (atlas_e2e), so they never write into the dev data.
# The run has its OWN API (:3300) and its OWN web server (:5199, build folder .next-e2e), so the developer's API on :3000 and web
# server on :5173 are never stopped or re-pointed (they used to be, which signed the developer out mid-work).
# Needs the database up (`docker compose up -d`). Extra arguments go to Playwright.
#
# Sign-in is Atlas's own (ADR 0021): the API runs with a throwaway signing key and the dev users alice, bob and carol seeded
# with their dev passwords (database/seeds/dev-native.sql). E2E_BASE_URL (default http://localhost:5173) is the address the
# browser uses; it is also the token issuer (default http://localhost:5199, this script's own web server).
set -e
cd "$(dirname "$0")/.."
set -a; . ./.env; set +a
PATH="$HOME/.cargo/bin:$PATH"
DEV_URL="$DATABASE_URL"
E2E_URL="${DEV_URL%/*}/atlas_e2e"
LOG="${TMPDIR:-/tmp}/atlas-e2e-api.log"
API_PORT="${E2E_API_PORT:-3300}"
WEB_PORT="${E2E_WEB_PORT:-5199}"
PUBLIC_URL="${E2E_BASE_URL:-http://localhost:$WEB_PORT}"
psql_e2e() { docker compose exec -T postgres psql -U atlas -v ON_ERROR_STOP=1 -q "$@"; }

cargo build -p atlas-api -p atlas-worker
psql_e2e -d atlas -c "DROP DATABASE IF EXISTS atlas_e2e WITH (FORCE)" -c "CREATE DATABASE atlas_e2e"
sqlx migrate run --database-url "$E2E_URL" --source database/migrations
psql_e2e -d atlas_e2e < database/seeds/dev.sql
psql_e2e -d atlas_e2e -v "issuer=$PUBLIC_URL" < database/seeds/dev-native.sql
# A throwaway signing key for this run only (never reused, never committed).
KEY="${TMPDIR:-/tmp}/atlas-e2e-signing-$$.pem"
openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out "$KEY" 2>/dev/null
chmod 600 "$KEY"

# The e-mail spec starts its own worker (and a loopback SMTP server) and needs the e2e database address.
export E2E_DATABASE_URL="$E2E_URL"
# The server secret that seals stored passwords (ADR 0039): exported so the e-mail spec's worker has the same one as the API.
export ATLAS_SECRETS_KEY="$(openssl rand -hex 32)"

# Only the processes started here are stopped on exit; whatever runs on :3000 and :5173 is left alone.
for p in "$API_PORT" "$WEB_PORT"; do
  [ -z "$(lsof -ti "tcp:$p" -sTCP:LISTEN 2>/dev/null)" ] || { echo "port $p is in use: stop what runs there or set E2E_API_PORT / E2E_WEB_PORT"; exit 1; }
done
cleanup() {
  for p in "$API_PORT" "$WEB_PORT"; do lsof -ti "tcp:$p" -sTCP:LISTEN 2>/dev/null | xargs kill 2>/dev/null || true; done
  [ -z "${KEY:-}" ] || rm -f "$KEY"
}
trap cleanup EXIT INT TERM

# ATLAS_DEMO=1 (ADR 0042, apps/web/e2e/demo.spec.ts) shows the demo banner and the Try button everywhere. ATLAS_BASE_DOMAIN=localhost and open sign-up: the organisations spec signs up and uses http://<slug>.localhost:<web port> (ADR 0022).
ATLAS_API_ADDR="127.0.0.1:$API_PORT" DATABASE_URL="$E2E_URL" ATLAS_PUBLIC_URL="$PUBLIC_URL" ATLAS_SIGNING_KEY_FILE="$KEY" \
  ATLAS_RATE_LIMIT_PER_MIN=0 ATLAS_BASE_DOMAIN=localhost ATLAS_SIGNUP=open ATLAS_DEMO=1 ATLAS_SIGNUP_LIMIT_PER_DAY=1000 ATLAS_AI_FAKE=1 ATLAS_EMAIL_ALLOW_PRIVATE=1 ATLAS_AI_ALLOW_PRIVATE=1 \
  nohup ./target/debug/atlas-api >"$LOG" 2>&1 &
for _ in $(seq 1 30); do curl -sf "localhost:$API_PORT/health" >/dev/null && break; sleep 1; done
curl -sf "localhost:$API_PORT/health" >/dev/null || { echo "API did not start, see $LOG"; exit 1; }
(cd apps/web && ATLAS_API_URL="http://localhost:$API_PORT" NEXT_DIST_DIR=.next-e2e nohup npx next dev -p "$WEB_PORT" >"$LOG.web" 2>&1 &)
for _ in $(seq 1 60); do curl -sf -o /dev/null "localhost:$WEB_PORT/" && break; sleep 1; done
curl -sf -o /dev/null "localhost:$WEB_PORT/" || { echo "web server did not start, see $LOG.web"; exit 1; }

# A freshly started API and a cold Next dev server make the first sign-ins slow enough to time out: one throwaway spec
# warms both (its result is ignored; it adds a few rows to atlas_e2e, which is rebuilt every run anyway).
(cd apps/web && E2E_BASE_URL="$PUBLIC_URL" npx playwright test e2e/account.spec.ts >/dev/null 2>&1 || true)
(cd apps/web && E2E_BASE_URL="$PUBLIC_URL" npx playwright test "$@")
