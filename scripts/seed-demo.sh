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
command -v node >/dev/null || { echo "Node 22+ is needed (https://nodejs.org)" >&2; exit 1; }
exec node tools/seed-demo/seed.mjs "$@"
