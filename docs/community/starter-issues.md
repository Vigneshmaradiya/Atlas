# Starter issues for new contributors

Thirteen small, well-scoped tasks, each checked against the code on `main` when this page was written (2026-12-26). They are **not yet created
as GitHub issues**: when the repository is public, `scripts/create-starter-issues.sh` prints the `gh issue create` commands (dry run) and, with
`--apply`, creates them. The script reads this file: each task is a `## N. Title` section with a `Labels:` line, and everything after the
`Size:` line up to the next heading becomes the issue body. Keep that shape when you edit.

Sizes: **XS** under an hour, **S** one to three hours, **M** half a day or more, and the work needs a decision first.
Never claim a check you did not run: say in the pull request what you ran.

## 1. Document ATLAS_API_ADDR

Labels: good first issue, type: docs
Size: XS

**Context.** The API listens on the address in `ATLAS_API_ADDR` (default `0.0.0.0:3000`, read in `apps/api/src/main.rs`), but the variable is not
mentioned in `.env.example`, in `docs/` or in `deploy/`. Someone who needs a second API on the same machine has to read the Rust code.

**Files.** `.env.example`, `docs/development/local-setup.md`.

**Acceptance criteria.**
- `.env.example` has a commented `ATLAS_API_ADDR` line with the default and one sentence on when to change it.
- `docs/development/local-setup.md` says that running a second API (for example for browser tests) needs a different address.
- No code changes. `node scripts/check-md-links.mjs docs/development/local-setup.md` passes.

## 2. Move the currencies guide into the user guide

Labels: good first issue, type: docs
Size: XS

**Context.** Every end-user page lives in `docs/user-guide/`, except `docs/user/currencies.md`, which sits alone in `docs/user/`. Three pages link to it
with `../user/currencies.md`: `docs/user-guide/concepts.md`, `docs/user-guide/finance.md` and `docs/user-guide/README.md`.

**Files.** `docs/user/currencies.md` (move with `git mv` to `docs/user-guide/currencies.md`) and the three pages above.

**Acceptance criteria.**
- The file lives in `docs/user-guide/`, the three links point to it, and `docs/user/` no longer exists.
- `grep -rn "user/currencies" .` finds nothing outside the changelog.
- Links inside the moved file still resolve (its own relative links change depth).
- `node scripts/check-public-site.mjs` and `node scripts/check-md-links.mjs docs/user-guide/*.md` pass.

## 3. Add the missing terms to the glossary

Labels: good first issue, type: docs
Size: XS

**Context.** `docs/user-guide/glossary.md` explains ERP words for end users, but several words the app and the guide use every day have no entry:
Reorder level, Production order, Stock count, Stock transfer, Supplier invoice, Customer invoice, Webhook, Custom field and Tenant (the guide says
"organisation" for the user-facing meaning).

**Files.** `docs/user-guide/glossary.md`. Check the words against `docs/user-guide/stock.md`, `manufacturing.md` and `administration.md`.

**Acceptance criteria.**
- Each term has one entry in the existing style (bold term, one to three plain sentences, how it shows up in Atlas), kept in alphabetical order.
- Nothing is described that Atlas does not do; where a feature is partial, say so as the other pages do.
- Links from the entry to the relevant guide page resolve.

## 4. User guide page: the partner network

Labels: help wanted, type: docs
Size: S

**Context.** Partners (two-way purchase orders between organisations, ADR 0026) have a screen at Administration > Partners and a help topic in the app,
but the user guide mentions them in one line (`docs/user-guide/administration.md`). A buyer or supplier has nowhere to read what an invitation does.

**Files.** New `docs/user-guide/partner-network.md`, a link in `docs/user-guide/README.md`; read `docs/decisions/0026-partner-network.md` and
`apps/web/src/help/organisation.ts` (the `partners` topic) first, and try the screen on the demo data.

**Acceptance criteria.**
- The page follows the shape of the other guide pages: who does the task, steps with menu names as they appear, what to expect, common mistakes.
- It says what is not built, taken from the ADR.
- It is linked from the guide index; `node scripts/check-public-site.mjs` passes (it requires every guide page to be in the index).

## 5. User guide page: custom fields

Labels: help wanted, type: docs
Size: S

**Context.** Administrators can add custom fields to documents (Administration > Custom fields, `apps/web/src/modules/administration/pages/CustomFields.tsx`),
but the user guide only lists the screen's name once, in `docs/user-guide/administration.md`.

**Files.** New `docs/user-guide/custom-fields.md`, a link in `docs/user-guide/README.md`; read `apps/web/src/help/integrations.ts` (the `customFields` topic).

**Acceptance criteria.**
- Steps for adding a field and where it then appears, one worked example with believable values, and the limits the help topic states.
- Linked from the guide index; `node scripts/check-public-site.mjs` passes.

## 6. Help topics for stock transfers and stock counts

Labels: good first issue, area: web
Size: S

**Context.** The in-app guide panel and the `/help` page are built from `apps/web/src/help/`. Topics exist for warehouses, products and purchase orders,
but not for the Stock transfers (`/stock-transfers`) and Stock counts (`/stock-counts`) screens, which are in the stock module manifest.

**Files.** `apps/web/src/help/lists.ts` (copy the shape of `warehouses`), `apps/web/src/help/index.ts` (add the topics to the "Products and stock" group);
`docs/user-guide/stock.md` has the facts.

**Acceptance criteria.**
- Two `HelpTopic` objects with `path` set to the screens above; 3 to 5 `how` points, at least 3 `steps`, one example, and `notBuilt` only if something is not built.
- `apps/web/e2e/help-topics.spec.ts` passes (it checks point counts and the 120-word limit per view; check `playwright.config.ts` for whether it wants the dev stack).
- `npx tsc --noEmit` and `npm run lint` pass in `apps/web`. Attach a screenshot of the guide panel on each screen.

## 7. Help topics for bills of materials and production orders

Labels: good first issue, area: web
Size: S

**Context.** Manufacturing screens (`/boms`, `/production-orders`, `/production-shortages`) have no help topic: the topics list in `apps/web/src/help/index.ts` has no
manufacturing group at all.

**Files.** `apps/web/src/help/` (a new `manufacturing.ts`), `apps/web/src/help/index.ts` (a new "Making things" group), `docs/user-guide/manufacturing.md` for the facts.

**Acceptance criteria.**
- Topics for BOMs and production orders in the existing shape, saying plainly what is not built (no routings, no order costing).
- The same checks as the previous issue pass, plus a screenshot of the panel on `/boms`.

## 8. Help topic for tax codes

Labels: good first issue, area: web
Size: S

**Context.** Finance has topics for posting rules, periods and statements, but not for Tax codes (`/tax-codes`) or the Tax summary (`/tax-summary`).

**Files.** `apps/web/src/help/finance.ts`, `apps/web/src/help/index.ts`; read `docs/decisions/0020-tax-engine.md` and the guide's finance page.

**Acceptance criteria.**
- One topic per screen, honest about scope: the tax engine makes no compliance claim for any country (say so).
- The checks from issue 6 pass; screenshot attached.

## 9. Run the accessibility check on more screens

Labels: help wanted, area: web, type: test
Size: S

**Context.** `apps/web/e2e/a11y.spec.ts` runs axe (WCAG 2.2 AA, serious and critical) over a list of screens in light and dark. The list covers purchasing, stock, master data
and administration, but none of the finance, controlling or manufacturing screens: for example `/trial-balance`, `/profit-loss`, `/supplier-invoices`, `/cost-centres`, `/boms`.

**Files.** `apps/web/e2e/a11y.spec.ts` (the `PAGES` array).

**Acceptance criteria.**
- At least five of those screens are added and the test passes, or each violation it finds is fixed in the screen's code (one pull request per kind of fix is fine).
- Run with `scripts/e2e-isolated.sh e2e/a11y.spec.ts` (needs Docker; see `docs/development/local-setup.md`). State the result.

## 10. Make the shell scripts shellcheck-clean

Labels: good first issue, type: chore
Size: XS

**Context.** `shellcheck -S warning scripts/*.sh` reports eight warnings in five scripts (`backup.sh`, `check-adr-links.sh` (3), `check-commits.sh` (2), `e2e-isolated.sh`, `upgrade.sh`);
no script has an error-level finding. `scripts/check.sh` does not run shellcheck.

**Files.** The five scripts above and `scripts/check.sh`.

**Acceptance criteria.**
- `shellcheck -S warning scripts/*.sh` prints nothing. Behaviour does not change: say how you checked each script still works.
- `scripts/check.sh` runs it as a step only when `shellcheck` is installed, in the style of the `cargo deny` step (skipped with a one-line note otherwise).

## 11. Write the proposal for translations

Labels: help wanted, type: design
Size: M

**Context.** The web app has no translation system: `apps/web/package.json` has no i18n library and screen text is written inline. "Translations" is listed as planned in the roadmap.
`apps/web/src/help/types.ts` already says help topics are plain data "so it can be translated". This is a design task: no application code yet.

**Files.** A new ADR in `docs/decisions/` (`NNNN-translations.md`, with the next free number stated in `docs/decisions/README.md`) and a line in its index.

**Acceptance criteria.**
- The ADR states the problem, compares at least two approaches (including what the choice adds as a dependency and why), and says what is deliberately not done (for example country-specific accounting terms, which need a qualified reviewer).
- It covers where strings live, how numbers, dates and money are formatted (`apps/web/src/lib/format.ts`), and how a missing translation falls back.
- `scripts/check-adr-links.sh` passes. Discuss the direction in the issue before writing.

## 12. Decide how to unit-test the web helpers

Labels: help wanted, type: test, type: design
Size: M

**Context.** `apps/web/src/lib/csv.ts` guards spreadsheet exports against formula injection (a cell starting with `=`, `+`, `@` or a tab gets a leading apostrophe), and nothing in
`apps/web/e2e/` tests `csvCell` or `toCsv`. The web app has Playwright end-to-end tests only; there is no unit-test runner, and adding one is a new dependency, which the project asks to justify.

**Files.** `apps/web/package.json`, `apps/web/src/lib/csv.ts`, a short ADR if you add a runner.

**Acceptance criteria.**
- Either a unit-test runner is added with a stated reason (and an ADR) plus tests for `csvCell` and `toCsv` covering quotes, commas, line breaks, formula prefixes and negative numbers, or the pull request instead tests them through the existing Playwright setup without a new dependency and explains the choice.
- `npm run lint`, `npx tsc --noEmit` and the new tests pass; the licence of any new package is on the allow-list in `scripts/check.sh`.

## 13. Point the web README at the quickstart

Labels: good first issue, type: docs
Size: XS

**Context.** `apps/web/README.md` lists the npm scripts but does not say how to get the API and a database to talk to, or that `./scripts/quickstart.sh` runs the whole stack with demo data.

**Files.** `apps/web/README.md`.

**Acceptance criteria.**
- Two or three lines: the quickstart for "I just want to see it", `docs/development/local-setup.md` for "I want to change it".
- Links resolve (`node scripts/check-md-links.mjs apps/web/README.md`).
