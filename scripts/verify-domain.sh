#!/bin/sh
# Marks a claimed custom domain as verified, from the database (ADR 0047). For an operator who has checked the DNS TXT record
# `_atlas-verify.<domain>` by hand (for example `dig TXT _atlas-verify.erp.acme.com`) when the API cannot reach its DNS lookup service.
# Usage: ./scripts/verify-domain.sh erp.acme.com
# Refuses when another organisation already verified the same name (the database enforces it).
set -eu
cd "$(dirname "$0")/.."
[ $# -eq 1 ] || { echo 'usage: verify-domain.sh erp.acme.com' >&2; exit 1; }
DOMAIN=$(printf '%s' "$1" | tr 'A-Z' 'a-z')
case "$DOMAIN" in *[!a-z0-9.-]*|"") echo "that does not look like a domain name" >&2; exit 1 ;; esac
set -a; . ./.env; set +a
PSQL="docker compose exec -T postgres psql -U atlas -d ${ATLAS_DB:-atlas} -v ON_ERROR_STOP=1 -q -t -A"
# psql only substitutes :variables in statements read from stdin, not in -c.
N=$(echo "UPDATE tenant_domains SET verified_at = COALESCE(verified_at, now()) WHERE domain = :'domain' RETURNING 1" | $PSQL -v "domain=$DOMAIN" | wc -l | tr -d ' ')
[ "$N" != 0 ] || { echo "no organisation has claimed $DOMAIN (add it in Administration > Organisation first)" >&2; exit 1; }
echo "$DOMAIN is verified for $N claim(s)."
