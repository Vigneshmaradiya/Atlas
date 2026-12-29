#!/bin/bash
# Starts everything Atlas needs inside one container, then keeps running while all of it does (ADR 0045).
# Every secret is made here at start and lives only in this container's memory and disk: the disk is wiped when the Space restarts.
set -eu
export PATH="$PATH:/usr/lib/postgresql/17/bin"
: "${PORT:=7860}"
# Hugging Face sets SPACE_HOST (owner-name.hf.space). Elsewhere set ATLAS_PUBLIC_URL yourself. This is the token issuer, so it must
# be the address people really visit.
ATLAS_PUBLIC_URL=${ATLAS_PUBLIC_URL:-${SPACE_HOST:+https://$SPACE_HOST}}
[ -n "$ATLAS_PUBLIC_URL" ] || { echo "atlas-space: set ATLAS_PUBLIC_URL (the address people visit, no trailing slash)" >&2; exit 1; }
export ATLAS_PUBLIC_URL

DATA=$HOME/pgdata PGPASS=$(openssl rand -hex 24)
rm -rf "$DATA"  # a restart in place keeps the old disk: this host keeps nothing, so start clean
PW=$(mktemp); echo "$PGPASS" > "$PW"
initdb -D "$DATA" -U atlas --pwfile="$PW" --auth-host=scram-sha-256 --auth-local=trust -E UTF8 >/dev/null
rm -f "$PW"
pg_ctl -D "$DATA" -w -l "$HOME/postgres.log" -o "-c listen_addresses=127.0.0.1 -c unix_socket_directories=/tmp -c shared_buffers=512MB -c effective_cache_size=4GB" start >/dev/null
createdb -h /tmp -U atlas atlas

export DATABASE_URL="postgres://atlas:$PGPASS@127.0.0.1:5432/atlas"
ATLAS_SIGNING_KEY=$(openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:3072 2>/dev/null | awk 'BEGIN{ORS="\\n"}1'); export ATLAS_SIGNING_KEY
ATLAS_SECRETS_KEY=$(openssl rand -hex 32); export ATLAS_SECRETS_KEY
# Demo mode with the same conservative caps install.sh --demo sets. Caddy is not here, so the one proxy in front is Hugging Face's.
export ATLAS_DEMO=1 ATLAS_SIGNUP=open ATLAS_DEMO_DAYS=${ATLAS_DEMO_DAYS:-1} ATLAS_DEMO_MAX_ORGS=100 ATLAS_DEMO_MAX_USERS=300 \
       ATLAS_SIGNUP_LIMIT_PER_DAY=100 ATLAS_TRUST_PROXY=${ATLAS_TRUST_PROXY:-1} ATLAS_AUTO_MIGRATE=true

atlas-api & API=$!
for _ in $(seq 1 120); do curl -fsS http://127.0.0.1:3000/health >/dev/null 2>&1 && break; sleep 1; done
curl -fsS http://127.0.0.1:3000/health >/dev/null || { echo "atlas-space: the API did not start" >&2; exit 1; }
atlas-worker & WORKER=$!
( cd /app && exec node server.js ) & WEB=$!

# Seed the shared demo organisation in the background (the same steps as scripts/demo-reset.sh): the site is up while it runs, but
# "Try with demo data" works only after the swap.
(
  TMP="demo-seed-$(openssl rand -hex 6)"
  if ATLAS_API=http://127.0.0.1:3000 node /seed/seed.mjs --fresh-tenant --slug "$TMP" --name "Larkspur Industrial" && atlas-api demo replace "$TMP"; then
    echo "atlas-space: demo organisation ready"
  else
    echo "atlas-space: the demo seed failed; the site is up without demo data" >&2
  fi
) &

stop() { kill "$WEB" "$WORKER" "$API" 2>/dev/null || true; pg_ctl -D "$DATA" -m fast stop >/dev/null 2>&1 || true; }
trap 'stop; exit 0' TERM INT
# If the API, worker or web server stops, stop everything so the platform restarts the container.
wait -n "$API" "$WORKER" "$WEB" || true
echo "atlas-space: a process stopped; shutting down" >&2
stop
exit 1
