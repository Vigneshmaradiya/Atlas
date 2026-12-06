#!/bin/sh
# Loads dev seed data into the local Compose Postgres (run the API once first so migrations exist).
cd "$(dirname "$0")/.." && docker compose exec -T postgres psql -U atlas -v ON_ERROR_STOP=1 -q < database/seeds/dev.sql && echo "seeded"
