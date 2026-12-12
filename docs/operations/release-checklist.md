# Release checklist

Run by the owner, by hand (there is no hosted CI, ADR 0034). From a clean `main`.

1. **Bump the version** in `Cargo.toml` (`[workspace.package] version`, the only place); regenerate the contract
   (`UPDATE_OPENAPI=1 cargo test -p atlas-api openapi`, `npm run gen:api`).
2. **Changelog**: move the `Unreleased` items of `CHANGELOG.md` under the new version heading with the release date; note any
   migration that needs attention (a `contract-ok` change, a slow backfill) under "Upgrade notes".
3. **Checks**: `scripts/check.sh --full` (includes `scripts/check-migrations.sh` and its fixtures, tests, lint, types, e2e).
4. **Upgrade test** from the previous release: `scripts/test-upgrade.sh <previous-tag>`; it must end with `OK`.
   On the upgraded database also run `atlas-api audit numbering` (document numbers have no gap or duplicate, ADR 0056) and `atlas-api audit verify-chain`.
5. **Images**: `scripts/release-images.sh vX.Y.Z` (a rehearsal build), then with `--push --latest`. The API image records the
   commit for `/version`.
6. **Try the kit**: on a scratch machine or project name, install the previous tag, then `./scripts/upgrade.sh --to vX.Y.Z`.
7. **Tag** `vX.Y.Z` on the merge commit, push the tag, publish the release notes from the changelog.
8. Optionally raise `database/migrations/.baseline` if this release stops supporting older starting schemas (and say so in the changelog).
