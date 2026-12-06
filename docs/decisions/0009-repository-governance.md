# 0009: Repository governance for many contributors

Status: accepted

## Decisions

| Area | Choice | Why |
|------|--------|-----|
| Branching | Trunk-based: protected `main`, short-lived `type/name` branches | One always-releasable line; long-lived branches rot and make merges painful. Unfinished work stays in a draft PR or behind a flag |
| Merging | PRs only, **squash**, branch deleted after merge | One reviewed commit per change, linear readable history, easy revert. Merge commits and rebase-merge are disabled |
| Commit/PR titles | Conventional Commits, checked on the PR title (`pr-title.yml`) | With squash the title is the commit. Release notes and SemVer bumps come from it. The check uses a shell regex, no third-party action |
| Review | CODEOWNERS ask owners to review. A required approval is **off for now** (see limits); all required checks are on | Security-sensitive paths (`crates/platform`, migrations, ADRs, `.github`, contracts) always get owner review |
| Required checks | Rust, Web, End-to-end, PR title, DCO; branch up to date | Nothing merges red |
| Releases | SemVer tags `vX.Y.Z` on `main`; GitHub release notes grouped by label (`.github/release.yml`). 0.x until the API is declared stable. `release/0.x` branches only for backports to an old line | Simple now; backport path exists when needed |
| Migrations | Forward-only, new file per change, never edited after merge, safe alongside the previous release | Rolling deploys and many authors |
| Decisions | Architecture/security/data-model changes need an ADR | Keeps the why next to the code |
| Dependencies | Dependabot weekly, grouped (Actions, Cargo, npm). Actions pinned to commit SHAs | Updates stay reviewable; a moved tag cannot change CI |
| Security | Private vulnerability reporting, `SECURITY.md` | No public disclosure of unfixed issues |

## Known limits and open points

- **One maintainer today, so no required approval.** GitHub does not let an author approve their own PR, so a
  required review would block every change. Turn on 1 required approval with code-owner review (and
  `enforce_admins`) when a second maintainer exists, and replace the single name in CODEOWNERS with a team.
- **Contributions from outside** are accepted under Apache-2.0 with a DCO sign-off (ADR 0010); the DCO check is a required status.
- No Code of Conduct contact address yet (needs a project email).
- No merge queue; add one when PR volume makes "branch up to date" painful.
