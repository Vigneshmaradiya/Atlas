# Atlas

**An open-source, AI-native operations platform for businesses.**

Atlas is an ambitious project to build an extensible business operations
platform, starting with procurement and inventory for manufacturing and
distribution businesses.

The long-term vision is a modular ERP that combines reliable, auditable
business workflows with AI-assisted analysis and automation. The project
is being developed with an open-source-first approach: the core
platform, frontend, AI services, APIs, and self-hosting tools are
intended to remain open source.

> **Project status:** Early-stage development. The architecture and
> product direction are being established. Features described in the
> roadmap are plans, not claims of current functionality.

## Why Atlas?

Businesses often manage purchasing, stock, suppliers, orders, and
financial information across disconnected tools. Traditional ERP systems
can be difficult to customise, while AI tools often lack the business
context and controls required to take reliable action.

Atlas aims to bring these capabilities together:

-   **A dependable operational core:** business rules, permissions,
    validations, and transactions are enforced by the platform.
-   **AI as a first-class interface:** users can ask questions about
    business operations and receive answers grounded in authorised
    business data.
-   **Governed automation:** AI can prepare recommendations and draft
    actions, while deterministic checks and human approvals control
    consequential changes.
-   **Open and extensible:** developers can inspect, run, adapt, and
    extend the software.
-   **Self-hostable:** organisations can retain control of their
    deployment and data.

Atlas is not intended to be an AI chatbot loosely connected to a
database. It is intended to be business software in which AI operates
through explicit, permission-aware tools and workflows.

## Initial focus

The first product milestone is a complete **procurement-to-inventory
workflow**:

1.  Create a company, warehouse, supplier, and product.
2.  Create a purchase order.
3.  Record a goods receipt.
4.  Update inventory through a traceable stock movement.
5.  Inspect the stock movement history.
6.  Enforce tenant isolation and prevent duplicate processing.

The first customer segment to investigate is small and medium-sized
manufacturing and distribution businesses, initially in India. This is a
starting hypothesis that will be tested with prospective users.

## Product direction

The project is intended to grow incrementally:

  -----------------------------------------------------------------------
  Stage                               Focus
  ----------------------------------- -----------------------------------
  1                                   Platform foundations,
                                      organisations, permissions, and
                                      master data

  2                                   Procurement and inventory

  3                                   Sales and finance

  4                                   Read-only AI assistance and
                                      business intelligence

  5                                   Approval-based AI workflows and
                                      document intelligence

  6                                   Manufacturing, integrations,
                                      localisation, and additional
                                      business modules
  -----------------------------------------------------------------------

The core ERP must remain useful when AI is disabled. AI features should
enhance operations, not become a dependency for basic business
correctness.

## AI principles

Atlas is being designed around a few non-negotiable principles:

-   **No unrestricted model access to the database.** AI interacts with
    business data through authenticated, typed platform tools.
-   **Permissions are enforced by the platform.** A model does not
    decide what a user is allowed to access.
-   **Business rules remain deterministic.** Rust services validate and
    execute consequential operations.
-   **Human approval for consequential actions.** For example, an
    AI-generated purchase order should be reviewed before submission.
-   **Auditable execution.** Tool calls and approved actions should be
    traceable.
-   **Evidence-grounded answers.** AI responses should identify the
    business records or sources supporting important claims.
-   **AI is optional.** Core workflows continue to work without an AI
    provider.

Uploaded documents and retrieved content are treated as untrusted input.
They must not be allowed to override system instructions, permissions,
or business rules.

## Planned technology

The initial architecture is a modular monolith with clear boundaries.
The stack is a working plan and may change through documented
architecture decisions.

  Area                         Planned technology
  ---------------------------- ----------------------------
  Backend and business logic   Rust, Axum, Tokio
  Database access              SQLx
  System of record             PostgreSQL
  Frontend                     React, TypeScript
  UI styling                   Tailwind CSS and shadcn/ui
  AI and ML services           Python
  API contracts                OpenAPI and JSON Schema
  Local development            Docker Compose
  Observability                OpenTelemetry foundations
  Future extension runtime     WebAssembly / Wasmtime

### Architectural boundaries

-   **Rust** owns business rules, authorisation checks, validation, and
    transactional writes.
-   **PostgreSQL** is the system of record.
-   **TypeScript** provides the user interface.
-   **Python** hosts AI/ML capabilities such as model integrations,
    forecasting, and document processing.
-   **AI tools** call authenticated platform APIs; they do not receive
    unrestricted database access.

The project will avoid premature microservices and infrastructure
complexity. Components will be separated when there is a demonstrated
technical or operational reason.

## Open-source approach

Atlas is intended to be an open-source-first project.

The intended public scope includes:

-   ERP backend and business modules
-   Web frontend
-   AI service and agent workflows
-   Database schemas and migrations
-   API and integration contracts
-   Self-hosting and local development configuration
-   Documentation, tests, and example extensions

The goal is to make the software useful to people who want to self-host
it, study it, adapt it, or contribute to it.

### Sustainability

Open source and commercial sustainability can coexist. The intended
business model is to keep the self-hosted community product available
while potentially charging for services that require ongoing operation
and support:

-   Managed cloud hosting
-   Enterprise deployment and support
-   Data migration and implementation
-   Custom integrations
-   Training and professional services

Any paid offering should provide operational value without making the
public project an intentionally crippled edition.

**Contributing:** see [CONTRIBUTING.md](CONTRIBUTING.md) for the workflow and
[SECURITY.md](SECURITY.md) for reporting vulnerabilities. Contributions are
accepted under the Developer Certificate of Origin (sign off your commits).

**Licence:** Atlas is licensed under the [Apache License 2.0](LICENSE).
The managed-cloud and enterprise offerings described above are built on
the same open codebase; see [ADR 0010](docs/decisions/0010-license-apache-2.md)
for why this licence was chosen and what it means for hosted competitors.

## Development principles

Atlas is being developed incrementally, with correctness and learning
prioritised over generating a large codebase quickly.

1.  Understand the business workflow before implementing it.
2.  Document important architectural decisions.
3.  Keep domain logic separate from transport and infrastructure code.
4.  Use database constraints as well as application validation.
5.  Use exact decimal types for money and quantities; never use
    floating-point values for financial calculations.
6.  Treat posted financial and inventory records as immutable ledger
    events; correct them through explicit reversals or adjustments.
7.  Make retryable operations idempotent.
8.  Enforce tenant boundaries in every relevant query and operation.
9.  Test successful flows, failure rollback, duplicate requests, and
    unauthorised access.
10. Keep documentation and setup instructions aligned with the actual
    implementation.

## Install

Atlas ships as container images and a Docker Compose file (Postgres, Keycloak, API, worker, web):

```sh
./scripts/install.sh && docker compose up -d
```

See the [install guide](docs/operations/install.md) for prerequisites, first login, backup and restore, upgrades and a security
checklist. To work on Atlas itself, use [local setup](docs/development/local-setup.md) instead.

## Contributing

Contributions will be welcome as the project becomes ready for external
development.

Potential contribution areas include:

-   Rust backend and domain modules
-   React and TypeScript frontend
-   AI and model integrations
-   ERP workflow research and domain modelling
-   Import/export and third-party integrations
-   Automated tests
-   Documentation and examples

Before contributing:

1.  Check the project issues and roadmap.
2.  Open an issue to discuss substantial changes before starting
    implementation.
3.  Keep pull requests focused and explain the problem they solve.
4.  Include tests for behavioural changes.
5.  Update relevant documentation.

Contribution guidelines, a code of conduct, and security-reporting
instructions will be added as the project matures. Until those documents
are available, open an issue to discuss a proposed contribution.

## Roadmap

The near-term priorities are:

-   [ ] Establish repository structure and development conventions
-   [ ] Document architecture decisions and domain boundaries
-   [ ] Set up Rust workspace and application foundation
-   [ ] Set up PostgreSQL migrations and test infrastructure
-   [ ] Implement organisation and tenant foundations
-   [ ] Implement products, suppliers, and warehouses
-   [ ] Implement purchase orders and goods receipts
-   [ ] Implement an auditable inventory movement ledger
-   [ ] Build a usable procurement and inventory interface
-   [ ] Add integration tests for tenant isolation and idempotency
-   [ ] Prototype read-only AI questions over authorised business data
-   [ ] Add approval-based AI actions

Roadmap items are subject to validation and may change as the project
develops.

Longer-term direction, with honest limits:

-   [Gap analysis against ERPNext](docs/strategy/erpnext-gap-analysis.md)
-   [Roadmap to broader ERP coverage](docs/strategy/roadmap.md), including what Atlas does not claim
-   [AI integration design (proposed)](docs/decisions/0030-ai-integration.md)

## Current status and how to follow

Atlas is at the planning and foundation stage. Do not use it for
production business operations until the relevant modules, security
controls, tests, backups, and operational procedures have been
implemented and independently evaluated.

As development progresses, this repository will become the source of
truth for:

-   Installation and development instructions
-   Supported features
-   Release notes
-   Known limitations
-   Contribution guidelines
-   Security policy

## Project values

-   Open development
-   Practical business outcomes
-   Correctness over impressive demos
-   Security and tenant isolation by design
-   Transparent AI behaviour
-   Useful documentation
-   Welcoming, constructive collaboration

------------------------------------------------------------------------

**Atlas is being built in the open, one reliable business workflow at a
time.**
