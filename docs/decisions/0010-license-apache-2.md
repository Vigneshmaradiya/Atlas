# 0010: Licence: Apache-2.0, contributions under DCO

Status: accepted (decided by the project owner)

## Decision

Atlas is licensed under the Apache License 2.0. Contributors certify their work with the Developer Certificate of
Origin (`Signed-off-by` on every commit, checked in CI). No CLA.

## Why

- Matches the blueprint's proposed licence and the "open-source-first, self-hostable" intent.
- Apache-2.0 is the lowest-friction licence for enterprises and contributors, and includes an explicit patent grant.
- A DCO is enough: because Atlas will not be relicensed under a different licence, there is no need for a CLA.

## Trade-off accepted (read this before building the commercial offering)

Apache-2.0 lets anyone, including a cloud provider, run Atlas as a paid hosted service without publishing their
changes or paying the project. The README's managed-cloud and enterprise offerings therefore have to compete on
operations, support, reliability and the features that are not in the open core, not on exclusivity of the code.
AGPL-3.0 would have restricted hosted forks, at the cost of enterprise adoption and the need for a CLA to dual-license.

## Consequences

- Changing the licence later needs agreement from every contributor (or their code removed), so this is hard to undo.
  That is a reason to decide now, and a reason the DCO (not a CLA) is the honest choice.
- Dependencies' licences must be compatible with Apache-2.0 (no GPL/AGPL runtime dependencies). Rust dependencies are checked in CI by
  `cargo deny` (`deny.toml`, workflow `licenses.yml`, runs when manifests or the lockfile change). npm dependencies are
  not checked yet.
- Files carry no per-file headers; `LICENSE` and `NOTICE` at the root cover the repository.
