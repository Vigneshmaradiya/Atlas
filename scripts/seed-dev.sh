#!/bin/sh
# Makes the dev signing key (if missing), migrates the local Compose Postgres (the same migrations the API applies at start, so
# the order of this script and the API does not matter) and loads the dev seed data. Needs sqlx-cli (see docs/development/local-setup.md).
# Seeds Atlas's own sign-in (ADR 0021): alice@acme.test, bob@globex.test and carol@acme.test, with the passwords alice-dev,
# bob-dev and carol-dev. Their account address is ATLAS_PUBLIC_URL from .env (default http://localhost:5173); it must be the
# address the API runs with. Safe to run again. Dev only.
set -e
cd "$(dirname "$0")/.."
[ ! -f .env ] || { set -a; . ./.env; set +a; }
PUBLIC=${ATLAS_PUBLIC_URL:-http://localhost:5173}
KEY=${ATLAS_SIGNING_KEY_FILE:-.atlas-signing-key.pem}
if [ ! -f "$KEY" ]; then
  openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:3072 -out "$KEY" 2>/dev/null
  chmod 600 "$KEY"
  echo "made the dev signing key $KEY (git-ignored)"
fi
PATH="$HOME/.cargo/bin:$PATH" # sqlx-cli lives here
sqlx migrate run --database-url "${DATABASE_URL:-postgres://atlas:atlas_dev@localhost:5432/atlas}" --source database/migrations
PSQL="docker compose exec -T postgres psql -U atlas -d ${ATLAS_DB:-atlas} -v ON_ERROR_STOP=1 -q"
$PSQL < database/seeds/dev.sql
$PSQL -v "issuer=${PUBLIC%/}" < database/seeds/dev-native.sql
echo "seeded (sign-in address ${PUBLIC%/})"
