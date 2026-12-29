#!/usr/bin/env bash
# Checks this computer is ready to work on Atlas and says what to install when it is not. Changes nothing.
#   scripts/doctor.sh            everything needed to run the checks and the dev stack
#   scripts/doctor.sh --docs     only what a documentation change needs (git; Node for the link checkers)
# Exit status is non-zero when a required tool is missing. "optional" lines never fail it.
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1
DOCS=0; [ "${1:-}" = "--docs" ] && DOCS=1
bad=0
have() { command -v "$1" >/dev/null 2>&1; }
ver() { "$@" 2>&1 | head -1; }
need() { # name, command, how to get it
  if have "$2"; then printf 'ok        %-12s %s\n' "$1" "$(ver "$2" --version)"; else printf 'MISSING   %-12s %s\n' "$1" "$3"; bad=1; fi
}
opt() {
  if have "$2"; then printf 'ok        %-12s %s\n' "$1" "$(ver "$2" --version)"; else printf 'optional  %-12s %s\n' "$1" "$3"; fi
}
need git git "https://git-scm.com/downloads"
need node node "Node 22 or newer: https://nodejs.org/"
if have node; then
  major=$(node -p 'process.versions.node.split(".")[0]')
  [ "$major" -ge 22 ] || { printf 'MISSING   %-12s Node %s found; apps/web needs 22 or newer\n' node "$major"; [ "$DOCS" = 1 ] || bad=1; }
fi
if [ "$DOCS" = 0 ]; then
  need rust cargo "https://rustup.rs/"
  need docker docker "Docker Desktop or Engine with the Compose plugin: https://docs.docker.com/get-docker/"
  if have docker; then
    if docker compose version >/dev/null 2>&1; then printf 'ok        %-12s %s\n' compose "$(docker compose version | head -1)"; else printf 'MISSING   %-12s the Compose plugin\n' compose; bad=1; fi
    if docker info >/dev/null 2>&1; then printf 'ok        %-12s running\n' "docker daemon"
    else printf 'MISSING   %-12s Docker is installed but not running: start it\n' "docker daemon"; bad=1; fi
  fi
  need openssl openssl "needed by scripts/install.sh to generate secrets"
  opt sqlx-cli sqlx "cargo install sqlx-cli --no-default-features --features postgres,rustls (only for working on migrations)"
  opt shellcheck shellcheck "brew install shellcheck, or your package manager (only for editing scripts)"
  opt gh gh "https://cli.github.com/ (only for the maintainer scripts)"
  if [ -f .env ]; then echo "ok        .env         present"; else echo "optional  .env         cp .env.example .env (for cargo run and docker compose in development)"; fi
  if [ -d apps/web/node_modules ]; then echo "ok        web deps     apps/web/node_modules present"; else echo "optional  web deps     cd apps/web && npm ci"; fi
  if have lsof; then
    for p in 3000 5173 5432 8081; do
      lsof -iTCP:"$p" -sTCP:LISTEN >/dev/null 2>&1 && printf 'note      port %-7s already in use (fine if it is your running Atlas)\n' "$p"
    done
  fi
fi
if [ "$bad" = 0 ]; then echo "doctor: ready"; else echo "doctor: install the MISSING items above, then run it again" >&2; fi
exit "$bad"
