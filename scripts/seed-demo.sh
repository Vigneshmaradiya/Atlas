#!/bin/sh
# Fills a RUNNING dev stack with believable demo data for the organisation Acme, through the real API (never SQL), so every
# legal number, audit entry and ledger hash-chain link is made by Atlas itself. Only adds records; a second run is a no-op
# (the marker is a disabled webhook endpoint). Needs Node 22+ and the API on ATLAS_API (default http://localhost:3000).
# Usage: ./scripts/seed-demo.sh [--only phase,phase | --finish]   (see docs/development/local-setup.md)
#        ./scripts/seed-demo.sh --fresh-tenant [--slug s] [--name n]   a NEW organisation with twelve months of backdated history
#        ./scripts/seed-demo.sh --history                               the same into an organisation whose ledger is empty
#        (--reset-demo is refused: ledgers are append-only. The two modes above need the API started with ATLAS_SIGNUP=open.)
set -e
cd "$(dirname "$0")/.."
# ATLAS_SEED_NETWORK=<docker network>: run the seeder in a node container on that network (a server without Node; ATLAS_API must be
# an address inside the network, for example http://api:3000). install.sh --demo uses it.
if [ -n "${ATLAS_SEED_NETWORK:-}" ]; then
  # The image is pinned to an exact version and digest (checked 2026-12-25); ATLAS_SEED_IMAGE overrides it, for example when you update Node on purpose.
  IMAGE=${ATLAS_SEED_IMAGE:-node:22.24.0-alpine@sha256:83d923b3c7447fd998cbada9d918d67f64efc7375a104f4ce681f0e8cd496400}
  exec docker run --rm --network "$ATLAS_SEED_NETWORK" -e ATLAS_API -e SEED_PACE_MS -v "$PWD/tools/seed-demo:/seed:ro" "$IMAGE" node /seed/seed.mjs "$@"
fi
command -v node >/dev/null || { echo "Node 22+ is needed (https://nodejs.org)" >&2; exit 1; }
exec node tools/seed-demo/seed.mjs "$@"
