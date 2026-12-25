#!/bin/sh
# Runs once when the container is created: installs the web dependencies and builds the API, the worker and the web app.
# The first build takes several minutes (Rust compiles from source). Nothing here needs a secret.
set -eu
cd "$(dirname "$0")/.."
(cd apps/web && npm ci && npm run build)
cargo build -p atlas-api -p atlas-worker
