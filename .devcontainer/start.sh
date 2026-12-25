#!/bin/sh
# Runs every time the container starts: Postgres (Docker Compose), then the API, the worker and the web app in the background, then
# the demo data once. Logs: /tmp/atlas-*.log. Sign in as alice@demo-co.test / Demo-Atlas-2026 once /tmp/atlas-seed.log says "Done".
set -eu
cd "$(dirname "$0")/.."
if [ -n "${CODESPACE_NAME:-}" ]; then PUBLIC="https://${CODESPACE_NAME}-5173.${GITHUB_CODESPACES_PORT_FORWARDING_DOMAIN}"; else PUBLIC=http://localhost:5173; fi
if [ ! -f .env ]; then
  cp .env.example .env
  # The address people use is the token issuer: it must be the forwarded address of THIS codespace.
  sed -i "s|^ATLAS_PUBLIC_URL=[^ ]*|ATLAS_PUBLIC_URL=$PUBLIC|" .env
fi
[ -f .atlas-signing-key.pem ] || { openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:3072 -out .atlas-signing-key.pem 2>/dev/null; chmod 600 .atlas-signing-key.pem; }
docker compose up -d --wait postgres
set -a; . ./.env; set +a
export ATLAS_AUTO_MIGRATE=true ATLAS_SIGNUP=open # the first organisation is always allowed; open lets the seed and visitors make more
up() { pgrep -f "$1" >/dev/null 2>&1; }
up "target/debug/atlas-api" || nohup ./target/debug/atlas-api > /tmp/atlas-api.log 2>&1 &
up "target/debug/atlas-worker" || nohup ./target/debug/atlas-worker > /tmp/atlas-worker.log 2>&1 &
up "next start" || (cd apps/web && nohup npm start > /tmp/atlas-web.log 2>&1 &)
for _ in $(seq 1 60); do curl -fsS http://localhost:3000/health >/dev/null 2>&1 && break; sleep 2; done
curl -fsS http://localhost:3000/health >/dev/null 2>&1 || { echo "the API did not start: see /tmp/atlas-api.log" >&2; exit 1; }
tenants=$(docker compose exec -T postgres psql -U atlas -d atlas -tAc "SELECT count(*) FROM tenants" | tr -d '[:space:]')
if [ "$tenants" = 0 ]; then
  echo "Loading demo data in the background (about 5 minutes): tail -f /tmp/atlas-seed.log"
  nohup ./scripts/seed-demo.sh --fresh-tenant --slug demo-co --name "Larkspur Industrial" > /tmp/atlas-seed.log 2>&1 &
fi
echo "Atlas: $PUBLIC   sign in as alice@demo-co.test / Demo-Atlas-2026 (after the demo data has loaded)"
