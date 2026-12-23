#!/bin/sh
# One-command self-host install for a Linux or macOS machine with Docker (ADR 0023).
#   ./scripts/install.sh                      local trial on http://localhost:8081
#   ./scripts/install.sh --domain atlas.example.com   public host: automatic HTTPS (needs DNS for atlas.example.com)
#   ./scripts/install.sh --admin "Acme Ltd" you@example.com    also create the first organisation and administrator
# Options: --build (build images from this checkout instead of pulling), --dry-run (print what would happen, change nothing).
# Safe to re-run: an existing deploy/.env is kept (its secrets belong to the database volume), images are updated, the stack is
# brought up to date.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
DEPLOY=$ROOT/deploy
ENVF=$DEPLOY/.env
DOMAIN="" BUILD=0 DRY=0 ORG="" EMAIL=""
while [ $# -gt 0 ]; do
  case $1 in
    --domain) [ $# -ge 2 ] || { echo "--domain needs a value" >&2; exit 2; }; DOMAIN=$2; shift 2 ;;
    --admin) [ $# -ge 3 ] || { echo '--admin needs "Organisation" email' >&2; exit 2; }; ORG=$2 EMAIL=$3; shift 3 ;;
    --build) BUILD=1; shift ;;
    --dry-run) DRY=1; shift ;;
    -h|--help) sed -n '2,8p' "$0"; exit 0 ;;
    *) echo "unknown option: $1 (see --help)" >&2; exit 2 ;;
  esac
done
case $DOMAIN in *[!a-zA-Z0-9.-]*) echo "--domain must be a plain host name like atlas.example.com" >&2; exit 2 ;; esac

say() { printf '%s\n' "$*"; }
run() { if [ $DRY = 1 ]; then say "[dry-run] $*"; else "$@"; fi; }
compose() { docker compose -f "$DEPLOY/docker-compose.yml" "$@"; }

# 1. Prerequisites
need() { command -v "$1" >/dev/null 2>&1 || { echo "missing prerequisite: $1 ($2)" >&2; exit 1; }; }
need openssl "used to generate secrets"
need docker "install Docker Engine or Docker Desktop first"
if [ $DRY = 0 ]; then
  docker info >/dev/null 2>&1 || { echo "Docker is installed but not running (or you lack permission to use it)" >&2; exit 1; }
  docker compose version >/dev/null 2>&1 || { echo "the Docker Compose plugin is required (docker compose version)" >&2; exit 1; }
fi
say "Prerequisites ok."

# 2. deploy/.env with generated secrets (never regenerated: Postgres keeps the first password in its volume)
if [ -f "$ENVF" ]; then
  say "deploy/.env exists: keeping its secrets and addresses."
  # An install from before Atlas signed people in itself has no token signing key yet (ADR 0025).
  if ! grep -q '^ATLAS_SIGNING_KEY=' "$ENVF"; then
    if [ $DRY = 1 ]; then say "[dry-run] would add ATLAS_SIGNING_KEY to deploy/.env"; else
      printf "ATLAS_SIGNING_KEY='%s'\n" "$(openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:3072 2>/dev/null | awk 'BEGIN{ORS="\\n"}1')" >> "$ENVF"
      say "Added a token signing key to deploy/.env."
    fi
  fi
  [ -z "$DOMAIN" ] || grep -q "^ATLAS_WEB_SITE=$DOMAIN\$" "$ENVF" || say "NOTE: --domain ignored; edit the addresses in deploy/.env yourself to change them."
else
  if [ -n "$DOMAIN" ]; then
    SUBS="ATLAS_WEB_URL=https://$DOMAIN ATLAS_WEB_SITE=$DOMAIN ATLAS_BIND=0.0.0.0 ATLAS_HTTP_PORT=80 ATLAS_HTTPS_PORT=443"
  else
    SUBS=""
  fi
  if [ $DRY = 1 ]; then
    say "[dry-run] would write deploy/.env (mode 600) from deploy/.env.example with random secrets and a token signing key${DOMAIN:+ and domain $DOMAIN}"
  else
    umask 077
    cp "$DEPLOY/.env.example" "$ENVF.tmp"
    for key in $(grep -o '=CHANGE_ME_[A-Z_]*' "$DEPLOY/.env.example" | cut -c2- | sort -u); do
      # Hex only, so the value is safe in URLs and in sed.
      sed "s|$key|$(openssl rand -hex 24)|g" "$ENVF.tmp" > "$ENVF.tmp2" && mv "$ENVF.tmp2" "$ENVF.tmp"
    done
    for kv in $SUBS; do
      sed "s|^${kv%%=*}=.*|$kv|" "$ENVF.tmp" > "$ENVF.tmp2" && mv "$ENVF.tmp2" "$ENVF.tmp"
    done
    # Atlas signs its own access tokens (ADR 0021): one RSA key, on a single line (\n between the PEM lines) so it fits in .env.
    printf "ATLAS_SIGNING_KEY='%s'\n" "$(openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:3072 2>/dev/null | awk 'BEGIN{ORS="\\n"}1')" >> "$ENVF.tmp"
    mv "$ENVF.tmp" "$ENVF"
    say "Wrote deploy/.env (mode 600). Back it up: the database is not recoverable without it."
  fi
fi

# 2b. The server secret that encrypts an AI provider key pasted in the browser (ADR 0040) and the SMTP password (ADR 0039), added to a new or an existing
# deploy/.env when absent. Unlike POSTGRES_PASSWORD it is not tied to the database volume: losing it only makes stored AI keys
# and the SMTP password unreadable (they are entered again). Existing values are never replaced.
if [ -f "$ENVF" ] && ! grep -q '^ATLAS_SECRETS_KEY=.' "$ENVF"; then
  if [ $DRY = 1 ]; then say "[dry-run] would add ATLAS_SECRETS_KEY to deploy/.env"; else
    grep -v '^ATLAS_SECRETS_KEY=' "$ENVF" > "$ENVF.tmp" || true
    printf 'ATLAS_SECRETS_KEY=%s\n' "$(openssl rand -hex 32)" >> "$ENVF.tmp"
    chmod 600 "$ENVF.tmp" && mv "$ENVF.tmp" "$ENVF"
    say "Added ATLAS_SECRETS_KEY to deploy/.env (it encrypts AI provider keys and the SMTP password). Back the file up."
  fi
fi

# 3. Images, then start
if [ $DRY = 1 ] && [ ! -f "$ENVF" ]; then
  say "[dry-run] would run: docker compose -f deploy/docker-compose.yml pull (falling back to build), then up -d --wait"
else
  if [ $BUILD = 0 ] && ! run compose pull --quiet; then
    say "Could not pull the published images: building from this checkout instead (slow the first time)."
    BUILD=1
  fi
  [ $BUILD = 0 ] || run compose build
  run compose up -d --wait --wait-timeout 600
fi

# 4. URL and first administrator
if [ -f "$ENVF" ]; then URL=$(grep '^ATLAS_WEB_URL=' "$ENVF" | cut -d= -f2-); else URL=${DOMAIN:+https://$DOMAIN}; URL=${URL:-http://localhost:8081}; fi

# The only place that calls the first-admin script. It reads ./.env and the Compose file of the checkout it sits in, so it runs from a
# throwaway copy that points at the deploy stack (and is deleted at once: it holds secrets). Adapt here if that script changes.
create_admin() {
  tmp=$(mktemp -d) && chmod 700 "$tmp" && trap 'rm -rf "$tmp"' EXIT
  mkdir "$tmp/scripts" && cp "$ROOT/scripts/create-first-admin.sh" "$tmp/scripts/" && cp "$ENVF" "$tmp/.env"
  COMPOSE_FILE=$DEPLOY/docker-compose.yml sh "$tmp/scripts/create-first-admin.sh" "$1" "$2"
}

if [ -n "$ORG" ]; then
  if [ $DRY = 1 ]; then say "[dry-run] would create the first organisation '$ORG' for $EMAIL"; else create_admin "$ORG" "$EMAIL"; fi
fi

say ""
say "Atlas is up at: $URL"
[ -n "$ORG" ] || say "Create the first administrator:  ./scripts/install.sh --admin \"Your organisation\" you@example.com"
say "Backup: ./scripts/backup.sh    Restore: ./scripts/restore.sh <file>    Upgrade: ./scripts/upgrade.sh    Guide: docs/operations/install.md"
