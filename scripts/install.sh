#!/bin/sh
# Writes .env for the production Compose stack, replacing every CHANGE_ME_* with a random secret.
# Usage: ./scripts/install.sh [web-url keycloak-url]   e.g. ./scripts/install.sh https://atlas.example.com https://id.example.com
# Refuses to overwrite an existing .env (your secrets live there).
set -eu
cd "$(dirname "$0")/.."

[ -f .env ] && { echo ".env already exists: leaving it alone. Move it away to generate a new one." >&2; exit 1; }
command -v openssl >/dev/null || { echo "openssl is required to generate secrets" >&2; exit 1; }

cp .env.production.example .env
chmod 600 .env
for key in $(grep -o '=CHANGE_ME_[A-Z_]*' .env.production.example | cut -c2- | sort -u); do
  # Hex only, so the value is safe in URLs and in sed.
  sed "s|$key|$(openssl rand -hex 24)|g" .env > .env.tmp && mv .env.tmp .env && chmod 600 .env
done
if [ $# -eq 2 ]; then
  sed "s|^ATLAS_WEB_URL=.*|ATLAS_WEB_URL=$1|; s|^ATLAS_KEYCLOAK_URL=.*|ATLAS_KEYCLOAK_URL=$2|" .env > .env.tmp && mv .env.tmp .env && chmod 600 .env
fi

echo "Wrote .env (mode 600). Next: docker compose up -d, then ./scripts/create-first-admin.sh"
echo "Keycloak admin console login: admin / $(grep '^KEYCLOAK_ADMIN_PASSWORD=' .env | cut -d= -f2)"
