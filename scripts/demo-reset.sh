#!/bin/sh
# Rebuilds the shared demo organisation that "Try with demo data" signs visitors in to (ADR 0042, docs/deploy/organisations.md).
# It seeds a NEW organisation under a temporary address with the seed-demo tool (through the real API, twelve months of history,
# a few minutes), then swaps it in (`atlas-api demo replace`, one transaction): the old shared organisation is dropped whole and the new one takes its address, never
# expires, and has its seeded accounts' passwords removed. The old demo stays usable while the seed runs; if the seed fails,
# nothing is swapped and the half-made organisation expires by itself.
#
# Needs: Node 22+, the API running with ATLAS_SIGNUP=open and ATLAS_DEMO=1, and a database user that is a superuser (the
# self-host kit's is). Settings (environment):
#   ATLAS_API              where the API is (default http://localhost:3000), used by the seed
#   ATLAS_DEMO_ORG_SLUG    the shared organisation's address (default atlas-demo; must be the API's setting too)
#   ATLAS_CLI              how to run an `atlas-api` command against the database (default: cargo run -q -p atlas-api --).
#                          On a server: ATLAS_CLI="docker compose exec -T api atlas-api"
#   DATABASE_URL           for the default ATLAS_CLI (read from .env when not set)
# Usage: ./scripts/demo-reset.sh          then, to run it every night at 03:00:
#   0 3 * * *  cd /path/to/atlas && ./scripts/demo-reset.sh >> /var/log/atlas-demo-reset.log 2>&1
set -e
cd "$(dirname "$0")/.."
if [ -z "${DATABASE_URL:-}" ] && [ -f .env ]; then set -a; . ./.env; set +a; fi
SLUG="${ATLAS_DEMO_ORG_SLUG:-atlas-demo}"
export ATLAS_DEMO_ORG_SLUG="$SLUG"
CLI="${ATLAS_CLI:-cargo run -q -p atlas-api --}"
# The seed signs up with a password that is in the repository, so the temporary address must not be guessable: until the swap, anyone
# who can find it could sign in as its administrator. (The swap also switches off whatever is configured in it, ADR 0042.)
TMP="demo-seed-$(openssl rand -hex 6)"

echo "demo-reset: seeding a new organisation at address $TMP (a few minutes)"
LOG="$(mktemp)"
trap 'rm -f "$LOG"' EXIT
rc=0
./scripts/seed-demo.sh --fresh-tenant --slug "$TMP" --name "Larkspur Industrial" > "$LOG" 2>&1 || rc=$?
cat "$LOG"
if [ "$rc" -ne 0 ]; then
  if grep -qE "demo is full right now|Too many organisations are being made" "$LOG"; then
    echo "demo-reset: the demo is at its organisation cap, so the new organisation could not be made. The old demo is unchanged." >&2
    echo "  Wait for expired organisations to be swept (hourly), drop some with \`atlas-api demo drop <address>\`, or raise ATLAS_DEMO_MAX_ORGS / ATLAS_DEMO_MAX_SIGNUPS_PER_HOUR on the API." >&2
  fi
  exit "$rc"
fi
echo "demo-reset: swapping it in as $SLUG"
# One command, one transaction: drops the old shared organisation and gives the new one its address. If it fails the old demo stays.
# shellcheck disable=SC2086 # ATLAS_CLI is a command line made of several words
$CLI demo replace "$TMP"
echo "demo-reset: done. Visitors now get $SLUG."
echo "To run this every night:  0 3 * * *  cd $(pwd) && ./scripts/demo-reset.sh >> /var/log/atlas-demo-reset.log 2>&1"
