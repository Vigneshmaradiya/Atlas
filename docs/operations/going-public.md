# Going public: checklist

The repository is private today. This page is what to check and switch on when the owner decides to make it public.
Audit date 2026-12-22, by `gitleaks` 8.30.1 over the full history (369 commits, all branches) and the working tree, plus greps.
No secret values are written here: only file, line and kind.

## Audit findings

| # | Severity | Finding | Verdict | Action |
|---|----------|---------|---------|--------|
| 1 | None | gitleaks `private-key` in `crates/platform/identity/src/native/test_key.pem`, `crates/platform/identity/tests/fixtures/test_key.pem`, `.../other_key.pem` | Test fixtures. Throwaway 2048-bit keys, loaded only by tests (`include_str!` under `#[cfg(test)]`, `include_bytes!` in `tests/identity.rs`). Not referenced by `deploy/`, `scripts/`, any Dockerfile or compose file, `.env.example` or `.env.production.example`. Their public keys differ from the dev signing key (`.atlas-signing-key.pem`, git-ignored, never committed). | Allowlisted by exact path in `.gitleaks.toml`. |
| 2 | None | gitleaks `generic-api-key` in `crates/platform/identity/src/native/tests.rs` (lines 166, 362, 392, 397 across history) | False positive: sample passwords of fake test accounts (`*@acme.test`) in sign-in unit tests. | Allowlisted by path in `.gitleaks.toml`. |
| 3 | None | URLs with a password: `postgres://atlas:<pw>@localhost...` in `.env.example`, `scripts/*.sh`; `deploy/docker-compose.yml` and `docker-compose.prod.yml` use `${POSTGRES_PASSWORD}`; `webhooks.rs:147` is a test of URL rejection | Dev-only values (the dev compose database is not exposed beyond localhost) or placeholders. `POSTGRES_PASSWORD` in the two production examples starts with `CHANGE...`; `install.sh` generates the real one. | None. |
| 4 | None | `database/seeds/dev-native.sql`: three argon2id hashes | Hashes of the documented throwaway dev passwords (`docs/development/local-setup.md`). | None. |
| 5 | None | Files ever added named like `.env`, `.pem`: `.env.example`, `.env.production.example`, `deploy/.env.example`, the three test keys | The real `.env` and `.atlas-signing-key.pem` are git-ignored and were never added. | None. |
| 6 | None | Provider tokens (GitHub, AWS, Slack, Google, `sk-`), PEM headers outside the three keys | No matches in tracked files. | None. |
| 7 | Low | The private development repository's commits carried the owner's personal e-mail address and the local username and machine name (in author fields and in `Signed-off-by` / `Co-authored-by` lines). | Resolved on 2026-12-29: the history was rewritten (`git filter-repo` with a mailmap and a text replacement over file contents and messages) into this new repository, so every commit uses the GitHub no-reply address. The old history exists only in a separate private archive repository. | Going forward: GitHub Settings > Emails > "Keep my email addresses private" and "Block command line pushes that expose my email", and `git config user.email <id>+Vigneshmaradiya@users.noreply.github.com`. Commit hashes and pull request numbers in older messages refer to the archive, not to this repository. |
| 8 | Low | Phone `+91 98765 43210` (`master-data` test, `Imports.tsx` example) | Obviously fake sample. | None. |
| 9 | Low | Owner's GitHub handle and `ghcr.io/vigneshmaradiya/atlas` in CODEOWNERS, SECURITY.md, issue config, deploy files | Public by nature of a public repo; the handle is a real GitHub user. | None. |
| 10 | None | `/Users/vignesh` or other personal paths in tracked files | None found (`git grep`). | None. |
| 11 | Low | `AGENTS.md` (untracked, in the owner's checkout only, copy of `CLAUDE.md`) and `.studio/` (ignored through `.git/info/exclude`) | Neither is tracked, so neither is published. `CLAUDE.md` is tracked on purpose (working agreement). | Do not `git add` `AGENTS.md`; delete it if it is unwanted. |

No real secret was found in the history, so nothing needs rotating and no history rewrite is proposed.
The one risk left is future commits: CI runs gitleaks, and the owner should turn on push protection (below).

## Before flipping visibility

- [ ] `LICENSE` (Apache-2.0), `NOTICE`, `THIRD_PARTY_NOTICES.md` exist at the root (present). Re-check `THIRD_PARTY_NOTICES.md` after the last dependency bump (`cargo deny check`, `scripts/check.sh --full` licences).
- [ ] `SECURITY.md` still says "private for now". Edit it after the flip, and first enable private vulnerability reporting (below), then click through Security > Report a vulnerability to confirm it opens. `.github/ISSUE_TEMPLATE/config.yml` links to the same page and works only after that toggle.
- [ ] `CODE_OF_CONDUCT.md` contact is the GitHub profile (`@Vigneshmaradiya`, a real account). It needs a contact option visible on that profile; consider a project address.
- [ ] Issue templates (`bug_report.yml`, `feature_request.yml`), `pull_request_template.md`, `release.yml` and `dependabot.yml` are present. Open the New Issue page after the flip and check them.
- [ ] `CODEOWNERS` uses `@Vigneshmaradiya`, which exists. A code owner must have write access, which the owner has.
- [ ] Personal paths: `git grep -n '/Users/'` must print nothing (it printed nothing on 2026-12-22).
- [ ] Rerun: `gitleaks git --redact -v --no-banner .` and `gitleaks dir --redact -v --no-banner .`: expect "no leaks found" (config is `.gitleaks.toml`).
- [ ] Look at the git author emails (finding 7) and decide.
- [ ] Read the open issues, PR comments and the `docs/strategy` files once for anything not meant for the public (client names, prices, plans).

## After flipping: repository settings

All free for public repositories.

1. Settings > Code security: enable Dependency graph, Dependabot alerts, Dependabot security updates, Secret scanning, **Push protection**, and Private vulnerability reporting. Code scanning (CodeQL default setup) is optional.
2. Settings > Actions > General: allow actions from GitHub and verified creators only; workflow permissions "Read repository contents" (the workflow already asks for `contents: read`); require approval for first-time contributors' workflow runs.
3. Settings > Branches > rule for `main`: require a pull request, require linear history, block force pushes, and require the status checks below. Add a required approval once there is a second maintainer (ADR 0006). If branch protection requires checks that do not exist yet (while private), PRs cannot merge: add them only after the first green run.

   | Required check | Job (in `.github/workflows/ci.yml`) | Runs on |
   |---|---|---|
   | `checks` | fmt, clippy, Rust tests with Postgres, web lint, types, generated API types (`scripts/check.sh`) | pull requests and `main` |
   | `commits` | DCO sign-off, Conventional Commit subjects, PR title | pull requests |
   | `secrets` | gitleaks over history and tree | pull requests and `main` |

   The end-to-end suite is not on GitHub (needs the whole stack, long run): keep running `scripts/check.sh --full` locally for risky changes.
4. Settings > General: allow squash merging only, default message "Pull request title"; enable "Automatically delete head branches".
5. Watch the first CI run and fix the workflow if needed: it was checked with actionlint but has not run on GitHub yet. Dependabot will propose bumps for the pinned action SHAs.
6. Update `SECURITY.md` (remove the "private for now" note) and the line in `CONTRIBUTING.md` if the checks change.

## Flip visibility

**DO NOT RUN until the owner says so.** Making a repository public cannot be fully undone: forks and clones made in the meantime keep the content.

```sh
gh repo view --json isPrivate,nameWithOwner                       # confirm the repository and that it is private
gh repo edit Vigneshmaradiya/Atlas --visibility public --accept-visibility-change-consequences
gh repo view --json isPrivate                                     # expect "isPrivate": false
```

To go back: `gh repo edit Vigneshmaradiya/Atlas --visibility private --accept-visibility-change-consequences`. The CI jobs then skip themselves again.
