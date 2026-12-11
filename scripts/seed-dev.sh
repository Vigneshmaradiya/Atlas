#!/bin/sh
# Loads dev seed data into the local Compose Postgres (run the API once first so migrations exist).
# For Atlas's own sign-in (ADR 0046) also pass the address the API runs with as ATLAS_PUBLIC_URL, e.g.
#   ATLAS_PUBLIC_URL=http://localhost:5173 ./scripts/seed-dev.sh
# which moves alice, bob and carol to native sign-in with their dev passwords (alice-dev, bob-dev, carol-dev).
# Without it they stay Keycloak users. Switching is one way for that database: reset it to go back (./scripts/reset-dev-db.sh).
set -e
cd "$(dirname "$0")/.."
PSQL="docker compose exec -T postgres psql -U atlas -v ON_ERROR_STOP=1 -q"
$PSQL < database/seeds/dev.sql
if [ -n "${ATLAS_PUBLIC_URL:-}" ]; then
  $PSQL -v "issuer=${ATLAS_PUBLIC_URL%/}" < database/seeds/dev-native.sql
  echo "seeded (native sign-in, issuer ${ATLAS_PUBLIC_URL%/})"
else
  echo "seeded"
fi
