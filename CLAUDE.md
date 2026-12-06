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
