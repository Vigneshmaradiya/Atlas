#!/bin/sh
# DESTROYS the local dev Postgres volume, then migrates and seeds it again. Dev only.
set -e
cd "$(dirname "$0")/.."
. ./.env
PATH="$HOME/.cargo/bin:$PATH" # sqlx-cli lives here
docker compose rm -sfv postgres >/dev/null
docker volume rm -f "$(basename "$PWD" | tr 'A-Z' 'a-z')_pgdata" >/dev/null
docker compose up -d --wait postgres >/dev/null
sqlx migrate run --source database/migrations
./scripts/seed-dev.sh
