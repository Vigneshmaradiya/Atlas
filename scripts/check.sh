#!/usr/bin/env bash
# The project's checks, run on your own machine (free). This replaces the paid CI service: see docs/decisions/0016-free-local-checks.md.
#   scripts/check.sh          fast: fmt, clippy, tests, web lint + types + generated API types
#   scripts/check.sh --full   also: web production build, dependency audit and licences, end-to-end tests
# Needs: Rust, Node 22, and Postgres from `docker compose up -d --wait postgres` (the Rust tests create their own databases).
set -euo pipefail
cd "$(dirname "$0")/.."
full=false; [ "${1:-}" = "--full" ] && full=true
step() { printf '\n\033[1m== %s\033[0m\n' "$*"; }

if [ -f .env ]; then set -a; . ./.env; set +a; fi

step "Decision records: references resolve"; scripts/check-adr-links.sh
step "Public site and community docs: tags, links, llms.txt in step (ADR 0044)"
node scripts/check-site.mjs
node scripts/check-md-links.mjs docs/index.md docs/community/*.md CONTRIBUTING.md llms.txt llms-full.txt
scripts/tests/github-setup.test.sh; scripts/tests/site-scripts.test.sh; scripts/tests/install-secrets-key.test.sh
step "Migrations: upgrade-safety lint (ADR 0027)"; scripts/tests/check-migrations.test.sh; scripts/check-migrations.sh
step "Rust: fmt";   cargo fmt --check
step "Rust: clippy"; cargo clippy --workspace --all-targets -- -D warnings
step "Rust: tests";  cargo test --workspace

cd apps/web
[ -d node_modules ] || npm ci
step "Web: lint";  npm run lint
step "Web: types"; npx tsc --noEmit
step "Web: generated API types are up to date"
npm run gen:api >/dev/null
git diff --exit-code -- src/api/schema.d.ts
cd ../..

if $full; then
  step "Web: build"; (cd apps/web && npm run build)
  step "Dependencies: npm audit (shipped, high and above)"; (cd apps/web && npm audit --omit=dev --audit-level=high)
  step "Dependencies: licences (shipped)"
  (cd apps/web && npx --yes license-checker-rseidelsohn@5.0.1 --production --summary --excludePackages "web@0.0.0" --excludePackagesStartingWith "@img/sharp-libvips" \
    --onlyAllow "MIT;ISC;Apache-2.0;BSD-2-Clause;BSD-3-Clause;0BSD;MPL-2.0;CC0-1.0;Unlicense;BlueOak-1.0.0;Python-2.0;OFL-1.1;CC-BY-4.0;(MIT OR CC0-1.0)")
  if command -v cargo-deny >/dev/null; then step "Rust: cargo deny"; cargo deny check; else echo "(cargo-deny not installed: skipped. cargo install cargo-deny)"; fi
  step "End-to-end (needs the dev stack: see docs/development/local-setup.md)"; scripts/e2e-isolated.sh
fi
printf '\n\033[1;32mAll checks passed.\033[0m\n'
