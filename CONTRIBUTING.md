# Contributing to Atlas

Thanks for helping. This page is the whole workflow; the reasons behind it are in
[ADR 0006](docs/decisions/0006-repository-governance.md). Read `CLAUDE.md` for the engineering rules (tenancy,
money, ledgers, audit) that every change must respect.

> **Licence and sign-off.** Atlas is licensed under [Apache-2.0](LICENSE). By contributing you agree your work
> is released under it. We use the [Developer Certificate of Origin](https://developercertificate.org/): sign off
> every commit with `git commit -s` (adds `Signed-off-by: Your Name <you@example.com>`). The **DCO** check fails
> a PR with unsigned commits; fix it with `git rebase --signoff main` and a force-push to your branch.

## The short version

1. For anything bigger than a small fix, **open an issue first** so we agree on the approach.
2. Branch from `main`: `feat/short-name`, `fix/short-name`, `docs/…`, `refactor/…`, `test/…`, `chore/…`.
3. Keep the PR **small and focused** (one concern). Add or update tests. Update docs and ADRs if behaviour or a decision changes.
4. Run the checks below locally, then open a PR. **The PR title must be a Conventional Commit** (it becomes the commit message).
5. Atlas pays for no CI service. The checks run on your machine (and, once the repository is public, also on GitHub's free runners: [ADR 0016](docs/decisions/0016-free-local-checks.md)): `scripts/install-hooks.sh` once, then every push runs `scripts/check.sh` (and the DCO / Conventional Commit check). Paste the result in the PR. Code owners are asked to review. Maintainers **squash-merge**.

## Branches and merging

- `main` is always releasable and protected: no direct pushes, PRs only, reviewed, linear history; the checks are `scripts/check.sh` (run on GitHub too once the repository is public) (a required approval is added once there is a second maintainer).
- Work happens on short-lived branches (days, not weeks). Contributors without write access use a fork.
- There are no long-lived `develop` or feature branches. Unfinished work merges behind a flag or stays in a draft PR.
- Release branches `release/0.x` are created only when an older line needs a security backport.
- Rebase on `main` before merging; do not merge `main` into your branch.

## Commit and PR titles (Conventional Commits)

`type(scope): summary` — types: `feat`, `fix`, `docs`, `refactor`, `test`, `perf`, `build`, `ci`, `chore`, `revert`.
Scopes are optional (`api`, `web`, `db`, `inventory`, `procurement`, `platform`…). Add `!` for a breaking change
(`feat(api)!: …`) and explain it in the body. Release notes and the version bump are derived from these titles.

## Checks to run before pushing

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace            # needs Postgres: docker compose up -d --wait postgres
cd apps/web && npm run lint && npm run build
npm run test:e2e                  # needs the full dev stack, see docs/development/local-setup.md
```

If you changed the API: `UPDATE_OPENAPI=1 cargo test -p atlas-api openapi` then `npm run gen:api` in `apps/web`,
and commit both generated files.

## Database migrations

- Add a new file `database/migrations/NNNN_name.sql` with the next number. **Never edit a migration that is
  merged.** If two PRs pick the same number, the later one renumbers on rebase.
- Migrations must be safe while the previous release is still running (add, backfill, then remove in a later
  release). Anything destructive needs an explicit note in the PR.
- Tenant tables need `tenant_id`, row level security and composite `(tenant_id, id)` foreign keys.

## Decisions

A change that alters architecture, security, data model or a public contract needs an ADR in `docs/decisions/`
(copy the format of the existing ones). Say what you chose, what you rejected, and what you did not build.

## Review

Code owners (`.github/CODEOWNERS`) review changes in their area; security-sensitive areas (`crates/platform`,
migrations) always need one. Reviewers check correctness, tenant isolation, tests, and that the change is no bigger
than it needs to be. Be kind; see the [Code of Conduct](CODE_OF_CONDUCT.md).

## Reporting security problems

Do not open a public issue. See [SECURITY.md](SECURITY.md).
