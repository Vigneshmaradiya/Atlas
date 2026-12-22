# Atlas ERP: working agreement

Read `PROJECT_BLUEPRINT.md` (vision, architecture, section 16-17 working agreement) and `plan.md` (execution plan).
Setup and checks: `docs/development/local-setup.md`. Decisions: `docs/decisions/`.

- Small, verifiable steps. Explain before coding. The user is learning: say what each concept is for.
- Rust owns business rules, permissions and transactional writes. AI never writes directly and is optional.
- Money and quantities are `NUMERIC`/`rust_decimal`, never floats. Ledgers are append-only; correct by reversal.
- Tenant-scoped data goes through `atlas_database::begin_tenant`; every tenant table has RLS and composite `(tenant_id, id)` FKs.
- State changes write an audit entry in the same transaction (`atlas_audit::record`).
- New migration files: `database/migrations/NNNN_name.sql` (a build.rs makes the app rebuild).
- No new dependency without a stated reason. Record material decisions as ADRs.
- Never claim a check passed unless it was run.
- Changes reach `main` only through a pull request from a short-lived branch (`feat/…`, `fix/…`). PR title = Conventional Commit; sign off commits (`git commit -s`). See `CONTRIBUTING.md`.

## Commands (all run from the repo root unless noted)

- Dev stack: `docker compose up -d`, `cargo run -p atlas-api` (:3000), `cd apps/web && npm run dev` (:5173). Demo data: `./scripts/seed-demo.sh`.
- Rust: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test -p <crate>`. After API changes: `UPDATE_OPENAPI=1 cargo test -p atlas-api openapi`, then `cd apps/web && npm run gen:api`.
- Web (in `apps/web`): `npx tsc --noEmit`, `npm run lint`. Before a UI PR read `docs/development/ui-review-checklist.md`.
- Browser tests: `scripts/e2e-isolated.sh [spec files]` (own ports 3300/5199 and DB `atlas_e2e`: never two runs at once). Put `~/.rustup/toolchains/stable-aarch64-apple-darwin/bin` on PATH.

## Hard-won rules

- A machine under load (check `uptime`, keep it under 12) makes browser tests fail at random; wait and rerun, do not debug a run made under load.
- A worktree needs its own `npm ci` in `apps/web` (no symlinked node_modules), its own Rust `target`, `COMPOSE_PROJECT_NAME=atlas`, and a copy of `.env`.
- Never `git add -A` at the repo root: untracked local files (`.env.bak-*`) must not be committed. Add paths explicitly.
- Restart the dev API after merging Rust changes (the running binary is not rebuilt automatically).
- Done means: the checks above were run and passed, screenshots were viewed for UI changes, and what was not checked is said.
