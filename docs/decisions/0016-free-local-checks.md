# 0016: Free, local checks instead of a paid CI service

Status: accepted (product owner's instruction, 2026-12-09: use only free things).

## Decision

- The GitHub Actions workflows (CI, DCO, PR title, licences) are removed. Hosted runners can stop working when billing does, which
  blocked every merge, and the project does not want to depend on a paid service.
- The same checks live in `scripts/check.sh` (fast: fmt, clippy, Rust tests, web lint, types, generated API types; `--full` adds the web
  build, dependency audit and licences, `cargo deny` if installed, and the end-to-end suite). `scripts/check-commits.sh` checks the DCO
  sign-off and the Conventional Commit subject.
- `scripts/install-hooks.sh` points git at `.githooks/`, so the checks run before every push. A contributor can skip them with
  `--no-verify`; the reviewer then asks for the output.
- Dependabot (free) stays.

## Consequences

- Nothing is enforced on GitHub any more: branch protection can no longer require status checks (there are none to report), so the
  maintainer must remove those required checks in the repository settings before a PR can merge, and then relies on review plus the
  local run pasted in the PR. This is weaker than an enforced remote check; accepting that is the point of this decision.
- Free alternatives if enforcement is wanted later: GitHub Actions on a self-hosted runner (free), or a public repository's free
  hosted minutes, or a self-hosted forge such as Forgejo with its own runner. Each is a separate decision.
- Releases are built locally with `docker build` (see the install guide); there is no release workflow.
