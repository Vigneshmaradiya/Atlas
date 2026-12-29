# Atlas ERP documentation map

Atlas is an open-source, self-hosted ERP (purchasing, stock, sales, finance, controlling, manufacturing) with a Rust API, PostgreSQL and a React web app. It is early stage: read
the status in the [README](../README.md) before relying on a module. This page lists every group of documents and what each is for.

## Try it and run it

- [Deploy Atlas for free](deploy/deploy-for-free.md): Codespaces, local quickstart, Oracle Always Free, own machine with a Cloudflare Tunnel.
- [Install Atlas](operations/install.md): Docker Compose install, first administrator, backup and restore, security checklist.
- [Hosting Atlas publicly on a free tier](deploy/free-hosting.md) and [the Oracle Always Free walkthrough](deploy/oracle-always-free.md): provider limits and steps.
- [Organisations and their own addresses](deploy/organisations.md): sign-up modes, demo mode, custom domains.
- [Web app on Cloudflare Pages](deploy/cloudflare-pages.md): the optional static export of the application.
- [Upgrading Atlas](operations/upgrades.md), [operations runbook](operations/runbook.md), [capacity and sizing](operations/capacity.md), [release checklist](operations/release-checklist.md).
- [E-mailing documents](operations/email.md), [AI assistant: providers and the key](operations/ai.md), [audit chain](operations/audit-chain.md), [document numbering and fiscal years](operations/numbering.md).

## Use it

- [User guide](user-guide/README.md): getting started, concepts, and a page per module (procure to pay, stock, quote to cash, finance, controlling, manufacturing, reports, administration).
- [Glossary of ERP terms](user-guide/glossary.md) and [FAQ and troubleshooting](user-guide/faq.md).

## Understand it

- [Architecture decision records](decisions/README.md): one short file per material decision, with an index by topic.
- [Project blueprint](../PROJECT_BLUEPRINT.md) (vision and working agreement) and [plan](../plan.md).
- [System design checklist](architecture/system-design-checklist.md), [UI roadmap](ui-roadmap.md), [design direction](design/matys-direction.md).

## Where it is going

- [Roadmap](strategy/roadmap.md) and what Atlas will not claim.
- [Atlas vs ERPNext: gap analysis](strategy/erpnext-gap-analysis.md), [gap analysis against ERPNext and SAP](strategy/gap-analysis.md), [product plan](strategy/product-plan.md), [compliance roadmap](strategy/compliance-roadmap.md).

## Build it and contribute

- [Contributing](../CONTRIBUTING.md): the workflow, a first pull request in ten minutes, the checks.
- [Local development setup](development/local-setup.md) and the [UI review checklist](development/ui-review-checklist.md).
- [Starter issues](community/starter-issues.md), [GitHub profile and Pages settings](community/github-profile.md), [launch kit](community/launch-kit.md) (for the maintainer).
- [Code of conduct](../CODE_OF_CONDUCT.md), [security policy](../SECURITY.md), [changelog](../CHANGELOG.md).

## For search engines and AI assistants

[llms.txt](../llms.txt) is a curated link list and [llms-full.txt](../llms-full.txt) a self-contained summary; [CITATION.cff](../CITATION.cff) and [codemeta.json](../codemeta.json)
hold citation metadata. The public site in [site/](../site/index.html) is plain HTML ([ADR 0044](decisions/0044-static-public-site.md)).
