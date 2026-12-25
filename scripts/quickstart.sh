#!/bin/sh
# Try Atlas on your own computer with one command: checks Docker and the port, starts the stack (pulls the published images, or builds
# them from this checkout when they are not published), loads believable demo data and prints where to sign in.
#   ./scripts/quickstart.sh              macOS or Linux with Docker (Desktop or Engine + the Compose plugin), about 4 GB of free memory
#   ./scripts/quickstart.sh --dry-run    check everything and print the plan, start nothing
#   ./scripts/quickstart.sh --build      build the images here instead of pulling them
# The first run builds or downloads images (several minutes) and seeds twelve months of demo data (a few more). Re-running is safe.
# It listens on this computer only (http://localhost:8081). Stop it: docker compose -f deploy/docker-compose.yml down   (add -v to erase the data)
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
DRY=0 BUILD=""
for a in "$@"; do
  case $a in
    --dry-run) DRY=1 ;;
    --build) BUILD="--build" ;;
    -h|--help) sed -n '2,8p' "$0"; exit 0 ;;
    *) echo "unknown option: $a (see --help)" >&2; exit 2 ;;
  esac
done
say() { printf '%s\n' "$*"; }
die() { printf 'quickstart: %s\n' "$*" >&2; exit 1; }
PORT=$(grep '^ATLAS_HTTP_PORT=' "$ROOT/deploy/.env" 2>/dev/null | cut -d= -f2- || true); PORT=${PORT:-8081}

# 1. Docker
command -v docker >/dev/null 2>&1 || die "Docker is not installed. Install Docker Desktop (macOS, Windows) or Docker Engine (Linux): https://docs.docker.com/get-docker/ then run this again."
docker info >/dev/null 2>&1 || die "Docker is installed but not running, or you may not use it. Start Docker Desktop, or on Linux add yourself to the docker group (sudo usermod -aG docker \$USER, then log in again)."
docker compose version >/dev/null 2>&1 || die "the Docker Compose plugin is missing (docker compose version fails). Update Docker Desktop, or install docker-compose-plugin."
command -v openssl >/dev/null 2>&1 || die "openssl is needed to generate secrets (install it with your package manager)."
say "Docker is ready."

# 2. The port. Busy is fine when it is our own stack (a re-run); otherwise something else owns it.
ours=$(docker compose -f "$ROOT/deploy/docker-compose.yml" ps -q caddy 2>/dev/null || true)
busy() { command -v nc >/dev/null 2>&1 && nc -z 127.0.0.1 "$PORT" >/dev/null 2>&1; } # without nc the check is skipped; Docker then reports a busy port itself
if [ -z "$ours" ] && busy; then
  die "port $PORT is already used by another program. Stop it, or set ATLAS_HTTP_PORT=<free port> in deploy/.env (create it first with ./scripts/install.sh) and run this again."
fi
say "Port $PORT is free (or already Atlas)."

# Sign-up open is needed by the demo data (it makes a second organisation) and is safe only while the install listens on this computer.
# An existing install that is reachable from elsewhere (ATLAS_BIND other than 127.0.0.1) is never changed by this script.
SIGNUP="--signup open"
if [ -f "$ROOT/deploy/.env" ]; then
  bind=$(grep '^ATLAS_BIND=' "$ROOT/deploy/.env" | cut -d= -f2- || true)
  [ "${bind:-127.0.0.1}" = 127.0.0.1 ] || die "deploy/.env makes this install reachable from other machines (ATLAS_BIND=$bind). quickstart.sh is for a local trial and will not change its sign-up mode. Use ./scripts/install.sh (see docs/operations/install.md)."
fi
if [ $DRY = 1 ]; then
  say "[dry-run] would run: ./scripts/install.sh $SIGNUP $BUILD"
  say "[dry-run] would load demo data once (./scripts/seed-demo.sh --fresh-tenant, in a node container on the stack's network)"
  say "[dry-run] would print http://localhost:$PORT and the demo sign-in"
  exit 0
fi

# 3. Start
# shellcheck disable=SC2086 # SIGNUP and BUILD are option words
"$ROOT/scripts/install.sh" $SIGNUP $BUILD

# 4. Demo data, once: an organisation that exists already means someone has used this install (the seed refuses to guess).
orgs=$(docker compose -f "$ROOT/deploy/docker-compose.yml" exec -T postgres psql -U atlas -d atlas -tAc "SELECT count(*) FROM tenants" 2>/dev/null | tr -d '[:space:]' || true)
SLUG=demo-co
if [ "${orgs:-}" = 0 ]; then
  say "Loading demo data (about 5 minutes)..."
  ATLAS_API=http://api:3000 ATLAS_SEED_NETWORK=atlas-selfhost_default "$ROOT/scripts/seed-demo.sh" --fresh-tenant --slug "$SLUG" --name "Larkspur Industrial" ||
    die "the demo data could not be loaded (see above). Atlas itself is running: sign up at http://localhost:$PORT, or run ./scripts/quickstart.sh again after removing the data with: docker compose -f deploy/docker-compose.yml down -v"
elif [ -z "${orgs:-}" ]; then
  die "could not ask the database whether demo data exists. Check: docker compose -f deploy/docker-compose.yml ps"
else
  say "This install already has an organisation: not loading demo data again."
fi

say ""
say "Atlas is running: http://localhost:$PORT"
say "Sign in as alice@$SLUG.test with the password Demo-Atlas-2026 (an administrator; the demo people all use that password)."
say "Stop it: docker compose -f deploy/docker-compose.yml down        Erase everything: add -v"
