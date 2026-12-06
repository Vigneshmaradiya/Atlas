<!-- The PR title must be a Conventional Commit, e.g. `feat(procurement): reverse goods receipts`. -->

## What and why

<!-- What changes, and the problem it solves. Link the issue: Closes #123 -->

## How it was checked

<!-- Tests added/run, manual steps, screenshots for UI. Do not tick what you did not run. -->

## Checklist

- [ ] Tests added or updated (including a failure/edge case, not only the happy path)
- [ ] Tenant isolation considered (RLS, composite foreign keys, permission check)
- [ ] Money and quantities use `NUMERIC`/decimal, never floats; ledgers are corrected by reversal
- [ ] State changes write an audit entry in the same transaction
- [ ] New migration is a new file; it is safe while the previous release still runs
- [ ] OpenAPI contract and generated TypeScript types regenerated (if the API changed)
- [ ] Docs or ADR updated (if behaviour or a decision changed)
- [ ] No new dependency, or the reason is stated here
