# How SAP is used, and what Atlas takes from it

Status: research note, 2026-12-12. Web sources are linked; points marked *(general knowledge)* come from common
SAP practice and were not re-verified in this pass. This note informs the plan (`product-plan.md`, workstreams I to L).
It makes no compliance claim and copies no SAP code, names or screens.

## 1. What SAP gives a company

| Layer | What it is | Atlas equivalent |
|---|---|---|
| Organisation model | Client (tenant) holds company codes (legal entities), plants, storage locations, purchasing orgs, sales orgs *(general knowledge)* | Tenant, companies, warehouses (exists); purchasing/sales org grouping is future |
| Modules | FI, CO, MM, SD, PP, WM, HR, PM, QM, CRM on one data model | Procurement, Sales, Inventory, Finance, Controlling, Manufacturing (exist) |
| Document chain | Requisition > PO > goods receipt > invoice verification > payment; quote > order > delivery > billing > receipt, each posting to FI | Exists (ADRs 0031, 0038, 0041) |
| Authorisation | Roles built from authorisation objects; Fiori catalogs decide which apps a role sees, spaces and pages decide the home layout ([SAP Learning](https://learning.sap.com/courses/exploring-the-authorization-concept-for-sap-fiori-on-sap-s-4hana/explaining-sap-fiori-authorization-model), [SAP blog](https://blogs.sap.com/2020/07/08/sap-fiori-for-sap-s-4hana-understanding-sap-business-roles/)) | Permissions + standard roles + nav by permission (exists); needs role-based **spaces** |
| Implementation | SAP Activate: Discover, Prepare, Explore, Realize, Deploy, Run; fit-to-standard workshops against best-practice content ([SAP blog](https://blogs.sap.com/2021/03/02/fit-to-standard-how-does-it-support-the-big-picture/)) | Setup wizard, industry packs, checklist (exists); needs sample data, migration kits, guided "fit" review |
| Cross-company | Intercompany billing inside one client; EDI/IDoc and B2B messages between separate companies, e.g. X12 850 order and 810 invoice ([SAP B2B](https://architecture.learning.sap.com/docs/ref-arch/e9b7df), [SAP PRESS](https://blog.sap-press.com/how-have-intercompany-sales-and-stock-transfers-evolved-in-sap)) | Nothing yet: this is workstream K |
| Business network | Ariba / SAP Business Network: a buyer invites a supplier, or a supplier walks up and requests a relationship; the buyer's invite template, branding and a registration landing page drive sign-up ([SAP Ariba note](https://support.ariba.com/item/view/195815)) | Workstream K |

## 2. How companies actually cross-communicate

1. **Inside one group** (several legal entities, one system): intercompany sales and stock transfers, with the
   selling company invoicing the buying company and the buying side receiving a matching supplier invoice.
   Atlas companies already share a tenant, so this is a link between two documents, not messaging.
2. **Between separate companies** (a buyer and its suppliers): the buyer issues a purchase order, the supplier
   confirms, ships (advance ship notice), invoices, and is paid. Large firms do this over EDI or a network; small
   firms over email and PDF. The network model adds: onboarding by invitation, a trading-relationship record
   both sides accept, and a shared document status.
3. **Two-way onboarding.** A buyer adds a supplier. The supplier gets an invitation. If the supplier already has an
   account the invite links to it (Ariba's "keep existing account or create a new one" question is a known
   confusion, so Atlas must say plainly what accepting does). A supplier can also request a relationship with a
   buyer (the "walk up" path).

## 3. What "role-based login" means in SAP terms

A person logs in once and sees a launchpad built from their role: catalogs grant the apps, a space and its pages
arrange them. Groups were superseded by spaces and pages. Composite roles are a known source of "I cannot see my
app" problems, so Atlas keeps roles flat and shows, in the UI, *why* a page is hidden (missing permission or module off).

## 4. Gaps in this pass

The searches did not return company-code design, client setup, or cXML details. Atlas does not need them for the
foundation: tenant = client, companies = company codes. Revisit before a purchasing-organisation model.

## 5. What this changes in the plan

- **I. Own identity.** Atlas issues its own sign-in (email and password, reset, invitation, session, optional
  OIDC/SSO as an add-on) so a company can self-host without running a separate identity service.
- **J. Organisations and domains.** Anyone can create an organisation (a tenant) from the public site; each has
  its own address (`acme.<base-domain>`, later a custom domain), its own users, and its own onboarding.
- **K. Partner network.** Tenants link as trading partners. A buyer's supplier invite creates or links a supplier
  organisation; the supplier works its own side (confirm PO, ship, invoice) in its own tenant. Documents travel
  by an append-only, signed exchange, never by one tenant reading another's tables (RLS stays absolute).
- **L. Hosting.** One-command self-host (compose file and installer), and a documented free public deployment.
- **M. Role spaces.** Each role lands on its own home and sees only its modules; admin sees all.
