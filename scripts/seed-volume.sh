#!/bin/sh
# DEV ONLY: adds thousands of suppliers and purchase orders to the local Postgres (after seed-dev.sh), to judge screens at real volume.
cd "$(dirname "$0")/.." && docker compose exec -T postgres psql -U atlas -v ON_ERROR_STOP=1 -q < database/seeds/volume.sql && echo "volume seeded"
