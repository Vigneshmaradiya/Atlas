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
#   --selfhost             the stack from deploy/docker-compose.yml (scripts/install.sh): seeds from a node container on its network and
#                          runs the CLI in the api container; takes the shared address from deploy/.env. Needs only Docker (no Node, no .env).
# Usage: ./scripts/demo-reset.sh          then, to run it every night at 03:00:
#   0 3 * * *  cd /path/to/atlas && ./scripts/demo-reset.sh >> /var/log/atlas-demo-reset.log 2>&1
set -e
cd "$(dirname "$0")/.."
SELF=""
if [ "${1:-}" = "--selfhost" ]; then
  SELF=" --selfhost"
  [ -f deploy/.env ] || { echo "demo-reset: deploy/.env not found: run ./scripts/install.sh first" >&2; exit 1; }
  ATLAS_DEMO_ORG_SLUG=$(grep '^ATLAS_DEMO_ORG_SLUG=.' deploy/.env | cut -d= -f2- || true); export ATLAS_DEMO_ORG_SLUG
  # DATABASE_URL is set only so a development .env is not read; the CLI runs inside the api container, which has the real one.
  export DATABASE_URL=unused ATLAS_API=http://api:3000 ATLAS_SEED_NETWORK=atlas-selfhost_default
  here=$(pwd); export ATLAS_CLI="docker compose -f $here/deploy/docker-compose.yml exec -T api atlas-api"
fi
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
echo "To run this every night:  0 3 * * *  cd $(pwd) && ./scripts/demo-reset.sh$SELF >> /var/log/atlas-demo-reset.log 2>&1"
