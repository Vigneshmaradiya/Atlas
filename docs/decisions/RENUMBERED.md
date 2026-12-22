# Renumbered decisions

In this change the decision records were pruned to the meaningful ones and the survivors renumbered with no gaps. Use this table to
translate an old number (in a link, a comment, an unmerged branch or a migration comment) to the new one. Migration files under
`database/migrations/` keep their old "ADR NNNN" comments on purpose: an applied migration must not change (sqlx checks its checksum).

| Old | New | Title |
|---|---|---|
| 0001 | 0001 | Tenant isolation |
| 0003 | 0002 | Audit log retention |
| 0004 | 0003 | Purchase order rules |
| 0006 | 0004 | Goods receipts and stock ledger |
| 0008 | 0005 | Companies and permission scope |
| 0009 | 0006 | Repository governance |
| 0010 | 0007 | Licence |
| 0011 | 0008 | Outbox worker |
| 0014 | 0009 | Extensibility |
| 0018 | 0010 | Next.js web frontend |
| 0019 | 0011 | Signed webhooks |
| 0020 | 0012 | Module map |
| 0024 | 0013 | Finance domain review |
| 0030 | 0014 | AI integration |
| 0031 | 0015 | Accounts payable |
| 0034 | 0016 | Free local checks |
| 0038 | 0017 | Accounts receivable |
| 0041 | 0018 | Stock valuation and posting |
| 0042 | 0019 | Workflow engine |
| 0043 | 0020 | Tax engine |
| 0046 | 0021 | Native identity |
| 0047 | 0022 | Organisations and domains |
| 0048 | 0023 | Deployment |
| 0050 | 0024 | Engineering foundations |
| 0051 | 0025 | Remove Keycloak |
| 0052 | 0026 | Partner network |
| 0053 | 0027 | Upgrades |
| 0055 | 0028 | Ledger hash chain |
| 0056 | 0029 | Fiscal calendar and numbering |
| 0057 | 0030 | Multi-currency |
| 0058 | 0031 | Design system |
| 0059 | 0032 | Financial statements and dashboards |
| 0062 | 0033 | Exchange differences |
| 0063 | 0034 | Design direction 2 |
| 0064 | 0035 | Ask Atlas |
| 0065 | 0036 | Dashboards |
| 0066 | 0037 | Company glossary (merged on main as 0066 just before this change) |

## Removed

Removed records stay in git history. Rules that were still true were copied into the record named here, under "Folded in from removed ADR NNNN"
(these headings use the old number of the removed record).

| Removed | Content folded into |
|---|---|
| 0002 token verification | 0025 |
| 0005 frontend stack | 0010 |
| 0013 web UI architecture | 0031 |
| 0017 approval workflow, 0027 requisition steps | 0019 |
| 0045 reporting layer | 0036 |
| 0049 role spaces, 0060 signature images | 0031 |
| 0061 cash flow and budget vs actual | 0032 |
| 0007, 0012, 0015, 0016, 0021, 0022, 0023, 0025, 0026, 0028, 0029, 0032, 0033, 0035, 0036, 0037, 0039, 0040, 0044, 0054 | nothing (history only) |
