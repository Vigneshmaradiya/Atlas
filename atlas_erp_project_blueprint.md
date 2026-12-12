# Atlas ERP --- Product Vision, Architecture & Build Plan

> Working project name: **Atlas ERP**\
> Status: Project brief / implementation guide\
> Primary builder: Solo developer, using Claude as a coding and learning
> partner\
> Initial architecture: Rust modular monolith + TypeScript frontend +
> Python AI services\
> Initial database: PostgreSQL\
> Proposed core licence: Apache-2.0 (confirm before public release)

------------------------------------------------------------------------

## 1. What I want to build

I want to build a modern, scalable, open-source, AI-native ERP platform.

The product should provide businesses with one integrated system for
managing their core operations: organisation structure, products,
suppliers, procurement, inventory, sales, finance, manufacturing,
workflows, and eventually HR and logistics.

The main differentiator is **AI-native business interaction**. Users
should be able to use the ERP through both:

1.  A conventional interface with dashboards, forms, tables, reports,
    and workflows.
2.  An AI assistant that understands the user's authorised business
    context, answers questions, analyses data, recommends actions, and
    prepares business transactions for approval.

The AI must not become the source of truth. Rust-based ERP business
logic and database transactions remain authoritative. AI can retrieve
information, make recommendations, and prepare drafts. Consequential
actions must pass deterministic validation and the required human
approval.

The system should be useful without any AI provider connected. Core ERP
functionality must continue to work if the AI service is disabled or
unavailable.

### Product vision in one sentence

Build an extensible open-source ERP with dependable transactional
foundations and an intelligent AI layer that makes business operations
easier to understand and execute.

------------------------------------------------------------------------

## 2. Product ambition and initial market

### Long-term ambition

Build a broad ERP platform with foundations capable of supporting:

-   Multi-tenant businesses.
-   Multiple legal entities and branches.
-   Multi-warehouse inventory.
-   Procurement and supplier management.
-   Sales and customer management.
-   Double-entry accounting and finance.
-   Manufacturing and production planning.
-   Workflow and approval automation.
-   HR, projects, and logistics.
-   Integrations and industry-specific extensions.
-   AI-assisted reporting, forecasting, document processing, and
    business workflows.

This is a long-term product ambition, not the first release scope.

### Initial target market

Start with **small and medium-sized manufacturing and distribution
businesses**.

These businesses provide a focused initial use case around purchasing,
suppliers, products, warehouses, stock, and finance. The architecture
should remain general enough to support other industries later.

### Product principles

1.  Correctness before feature count.
2.  AI assists business operations; it does not override business rules.
3.  Open-source core functionality must be genuinely usable.
4.  Modular design without premature microservices.
5.  Tenant isolation and auditability from the beginning.
6.  Explicit APIs and documented extension points.
7.  Build complete business workflows, not disconnected CRUD screens.
8.  Prefer boring, proven infrastructure until measured requirements
    justify complexity.

------------------------------------------------------------------------

## 3. Architectural decisions

These are the initial defaults. Record any change as an Architecture
Decision Record (ADR), including the reason and trade-offs.

  -----------------------------------------------------------------------
  Area                                Initial decision
  ----------------------------------- -----------------------------------
  Backend                             Rust

  HTTP framework                      Axum

  Async runtime                       Tokio

  Database                            PostgreSQL

  Database access                     SQLx

  Frontend                            React + TypeScript

  UI styling/components               Tailwind CSS + shadcn/ui

  API contract                        OpenAPI

  AI services                         Python

  AI API framework                    FastAPI, if an HTTP service is
                                      needed

  AI data access                      Authenticated Rust API/tools; no
                                      direct writes to ERP tables

  Vector retrieval                    pgvector initially, only when
                                      needed

  Extension runtime                   Wasmtime / WebAssembly, in a later
                                      phase

  Authentication                      OIDC-compatible identity provider;
                                      (Atlas issues its own tokens, ADR 0051)

  Local development                   Docker Compose

  Observability                       Structured logs and OpenTelemetry
                                      foundations

  Initial architecture                Modular monolith

  Initial messaging                   PostgreSQL transactional outbox and
                                      background worker

  Core licence                        Apache-2.0, subject to final review
  -----------------------------------------------------------------------

### Why a hybrid architecture?

-   **Rust** owns business rules, transactions, validation, permissions,
    and authoritative data changes.
-   **TypeScript** owns the user interface.
-   **Python** owns AI/ML workloads, model integrations, document
    processing, and evaluation.
-   **WebAssembly** can later provide sandboxed extensions.

Do not use multiple languages just for novelty. Each language must have
a clear boundary and responsibility.

### Why a modular monolith?

The first version should be one deployable Rust backend with clearly
separated domain modules. This reduces operational complexity for a solo
developer.

Do not begin with microservices, Kubernetes, Kafka, distributed SQL, or
a large collection of infrastructure components. Split services only
when workload, deployment independence, security isolation, or team
structure makes it worthwhile.

------------------------------------------------------------------------

## 4. High-level system design

``` text
                         USERS
                           |
                           v
                React + TypeScript Web App
          Dashboards | Forms | Reports | AI Copilot
                           |
                    HTTPS / REST
                           |
                           v
                  Rust API Application
                         Axum
                           |
        +------------------+------------------+
        |                  |                  |
        v                  v                  v
  Platform Layer      ERP Domains        AI Tool Gateway
  - Tenancy           - Procurement      - Authenticated tools
  - Identity          - Inventory        - Permission checks
  - Permissions       - Sales             - Input validation
  - Audit             - Finance           - Approval policies
  - Configuration    - Manufacturing
                      - Workflow
        |                  |
        +------------------+
                           |
                           v
                       PostgreSQL
       Business data | Ledgers | Audit | Outbox | Jobs
                           |
               +-----------+-----------+
               |                       |
               v                       v
        Python AI Service        Background Workers
        - Model routing          - Outbox publishing
        - AI orchestration       - Document processing
        - RAG/retrieval          - Async business tasks
        - Forecasting
        - Evaluations
               |
               v
        Model Providers
  Cloud APIs | Local models | Compatible endpoints

        Later extension boundary:
        Rust application <--> Wasmtime / WebAssembly plugins
```

### Trust boundaries

-   The browser is untrusted.
-   AI output is untrusted.
-   Retrieved documents are untrusted input.
-   Every business action must be validated by Rust.
-   The database must enforce constraints in addition to application
    checks.
-   AI tools must enforce permissions independently of model
    instructions.
-   Python AI services must not connect directly to the production ERP
    database for writes.

------------------------------------------------------------------------

## 5. Product modules and ownership

The long-term product is broad, but modules should be implemented only
when their dependencies and workflows are understood.

  -----------------------------------------------------------------------
  Domain                              Responsibility
  ----------------------------------- -----------------------------------
  Organisation                        Tenants, legal companies, business
                                      units, branches, warehouses

  Identity and access                 Users, roles, permissions,
                                      sessions, authentication
                                      integration

  Master data                         Products, categories, units,
                                      customers, suppliers, addresses

  Procurement                         Requisitions, purchase orders,
                                      supplier workflows, receipts

  Inventory                           Stock ledger, balances,
                                      reservations, transfers,
                                      adjustments, valuation

  Sales                               Quotations, sales orders,
                                      fulfilment, shipments, customer
                                      invoices

  Finance                             Chart of accounts, periods,
                                      journals, payments, taxes,
                                      reconciliation

  Manufacturing                       Bills of materials, production
                                      orders, work centres, material
                                      consumption

  Workflow                            Definitions, instances, approvals,
                                      transitions

  Audit                               Actor, action, entity, timestamp,
                                      correlation and relevant change
                                      metadata

  Integrations                        External APIs, webhooks,
                                      import/export, connector
                                      configuration

  AI platform                         Providers, models, agents, tools,
                                      conversations, runs, approvals,
                                      evaluations

  HR (later)                          Employees, leave, attendance,
                                      payroll integrations

  Projects (later)                    Projects, tasks, time, project
                                      costs

  Logistics (later)                   Dispatch, carriers, tracking,
                                      delivery workflows
  -----------------------------------------------------------------------

### Domain ownership rule

Each domain owns its business rules and application operations. Other
domains must not reach into its internal repository implementation or
silently modify its tables.

Cross-domain workflows should use explicit application interfaces and
domain events. Operations that must be atomic should remain within one
database transaction.

------------------------------------------------------------------------

## 6. Repository structure

Use a Rust workspace, with the frontend and Python AI service in the
same repository initially.

``` text
atlas-erp/
├── apps/
│   ├── api/                       # Rust Axum server
│   ├── web/                       # React + TypeScript
│   └── ai-service/                # Python AI service
│
├── crates/
│   ├── platform/
│   │   ├── tenancy/
│   │   ├── identity/
│   │   ├── permissions/
│   │   ├── audit/
│   │   ├── configuration/
│   │   └── errors/
│   │
│   ├── infrastructure/
│   │   ├── database/
│   │   ├── jobs/
│   │   ├── messaging/
│   │   ├── storage/
│   │   └── observability/
│   │
│   ├── domains/
│   │   ├── organisation/
│   │   ├── master-data/
│   │   ├── procurement/
│   │   ├── inventory/
│   │   ├── sales/
│   │   ├── finance/
│   │   ├── manufacturing/
│   │   └── workflow/
│   │
│   ├── ai-contracts/
│   ├── plugin-runtime/            # Later
│   └── shared-types/
│
├── ai/
│   ├── providers/
│   ├── agents/
│   ├── tools/
│   ├── retrieval/
│   ├── forecasting/
│   ├── document-intelligence/
│   └── evaluations/
│
├── database/
│   ├── migrations/
│   ├── seeds/
│   └── fixtures/
│
├── contracts/
│   ├── openapi/
│   ├── events/
│   └── json-schema/
│
├── extensions/
│   └── examples/
│
├── infrastructure/
│   ├── docker/
│   └── deployment/
│
├── docs/
│   ├── architecture/
│   ├── decisions/
│   ├── product/
│   ├── domains/
│   ├── security/
│   └── development/
│
├── scripts/
├── tests/
├── Cargo.toml
├── pyproject.toml
├── package.json
├── docker-compose.yml
├── LICENSE
├── README.md
├── CONTRIBUTING.md
└── CLAUDE.md
```

Do not create empty crates for every future module at the beginning.
Create the workspace foundation and add domain crates when they are
about to be implemented.

------------------------------------------------------------------------

## 7. Database design principles

PostgreSQL is the initial system of record.

### General rules

-   Use UUID primary keys.
-   Include `tenant_id` on tenant-owned business data.
-   Include creation and update timestamps where appropriate.
-   Record the acting user for important business operations.
-   Use foreign keys, unique constraints, check constraints, and
    indexes.
-   Use `NUMERIC` for money and precise quantities, never floating-point
    types.
-   Use explicit status/state transitions.
-   Use database migrations committed to version control.
-   Enforce tenant boundaries in application queries and add PostgreSQL
    Row-Level Security as defence in depth.
-   Make financial and stock ledgers append-only after posting.
-   Use reversals and adjustment records rather than rewriting posted
    history.

### Initial core entities

**Organisation and access** - tenants - companies - business_units -
branches - warehouses - users - roles - permissions - user_roles -
role_permissions

**Master data** - products - product_categories - units_of_measure -
customers - suppliers - addresses - contacts

**Procurement** - purchase_requisitions - purchase_requisition_items -
purchase_orders - purchase_order_items - goods_receipts -
goods_receipt_items

**Inventory** - stock_movements - stock_balances - stock_reservations -
stock_transfers - stock_adjustments - inventory_valuation_layers

**Sales** - quotations - quotation_items - sales_orders -
sales_order_items - shipments - shipment_items - customer_invoices

**Finance** - accounts - fiscal_years - accounting_periods -
journal_entries - journal_lines - payments - bank_accounts - tax_codes

**Workflow and platform** - workflow_definitions - workflow_instances -
approval_requests - approval_actions - audit_logs - outbox_events -
idempotency_keys

**AI platform, introduced later** - ai_providers - ai_models -
ai_agents - ai_tools - ai_conversations - ai_messages - ai_runs -
ai_tool_executions - ai_approvals - ai_evaluations - ai_documents

This is a logical inventory, not a request to create every table in the
first migration. Model and migrate only the entities needed for the
current vertical slice.

### Important business invariants

1.  A posted journal entry must balance: total debits equal total
    credits.
2.  Posted journal entries must not be silently edited or deleted.
3.  Stock movements are historical records; balances are derived
    projections.
4.  Receiving the same goods receipt twice must not duplicate stock.
5.  A purchase order cannot be received beyond allowed quantities unless
    an explicit over-receipt policy permits it.
6.  Tenant-owned records must not reference records belonging to another
    tenant.
7.  Document numbers must be generated safely under concurrency.
8.  Financial and inventory operations must be transactionally
    consistent.
9.  All consequential AI actions must pass the same validation and
    permission rules as ordinary user actions.

------------------------------------------------------------------------

## 8. AI-native product design

AI is the main differentiator. It should be integrated into business
workflows, not bolted on as a generic chatbot.

### AI capabilities, in order

**First AI release** - Natural-language questions about authorised ERP
data. - Context-aware answers with references to source records. - Basic
business summaries. - AI execution history. - Model-provider
configuration. - Evaluation tests for representative questions.

**Next** - Inventory risk and reorder recommendations. - Supplier
comparison. - Invoice and document extraction. - Draft purchase
orders. - Approval workflow integration.

**Later** - Demand forecasting. - Cash-flow forecasting. - Manufacturing
planning assistance. - Multi-step business agents. - Workflow
generation. - Industry-specific AI assistants.

### AI tool architecture

The model should call explicitly defined tools. It must not receive
unrestricted database credentials.

Example tools:

``` text
get_inventory(product_id, warehouse_id)
get_supplier_history(supplier_id)
get_purchase_orders(status, date_range)
get_sales_summary(period)
get_financial_summary(period)
create_purchase_order_draft(input)
submit_document_for_approval(document_id)
```

Each tool needs: - A typed input schema. - A typed output schema. - A
permission requirement. - Tenant context. - Validation rules. -
Execution and timeout policy. - Audit logging. - Idempotency for write
operations. - A clear read-only or write-capable classification.

### AI action lifecycle

1.  User submits a natural-language request.
2.  The AI layer identifies the intent and proposes tool calls.
3.  Rust checks the user's identity, tenant, permissions, and tool
    input.
4.  Read tools retrieve authorised business information.
5.  The model produces an explanation or proposed action.
6.  Write actions create drafts first.
7.  A user approves consequential changes.
8.  Rust validates and commits the transaction.
9.  Audit and AI execution records capture what happened.

### AI safety requirements

-   Never trust the model to enforce permissions.
-   Never execute arbitrary SQL generated by the model.
-   Treat uploaded documents and retrieved text as untrusted data.
-   Do not allow prompt instructions in documents to override tool
    policies.
-   Require approval for consequential writes.
-   Track model, prompt, tool, and evaluation versions.
-   Provide cost limits and usage controls.
-   Allow administrators to disable AI or individual tools.
-   Keep AI optional for all core ERP workflows.

------------------------------------------------------------------------

## 9. Inventory and finance correctness

These are high-risk ERP domains. Learn their business rules before
building complex automation.

### Inventory

Use an immutable stock movement ledger as the historical source of
truth. Maintain stock balances as a projection for fast reads.

A goods receipt should be one database transaction that: 1. Validates
the purchase order and received quantities. 2. Creates the goods
receipt. 3. Creates stock movement records. 4. Updates the stock balance
projection. 5. Updates the purchase order's received status/quantities.
6. Writes an outbox event. 7. Commits.

Protect against duplicate requests with idempotency keys and database
constraints.

### Finance

Finance should be implemented with accounting domain knowledge and
appropriate review.

Core concepts include: - Chart of accounts. - Fiscal years and
periods. - Journal entries and journal lines. - Debits and credits. -
Posting and reversal. - Accounts payable and receivable. - Tax codes and
tax jurisdictions. - Payment allocation. - Reconciliation.

Do not claim compliance with a country's accounting or tax rules until
those rules have been implemented, tested, and reviewed by qualified
domain experts.

------------------------------------------------------------------------

## 10. Scalability and infrastructure progression

Start simple and add infrastructure when justified by measured needs.

  -----------------------------------------------------------------------
  Stage                               Architecture
  ----------------------------------- -----------------------------------
  Local development                   Docker Compose, Rust API, React
                                      app, PostgreSQL

  First usable deployment             Single backend deployment,
                                      PostgreSQL, separate AI process if
                                      needed

  Background processing               Independent workers and
                                      transactional outbox

  Growing workload                    Connection pooling, query
                                      optimisation, read replicas

  Larger event workload               Introduce a broker such as NATS or
                                      Kafka when justified

  Large deployment                    Partitioning, carefully selected
                                      service boundaries, high
                                      availability

  Enterprise operations               Kubernetes if operational scale
                                      requires it, disaster recovery,
                                      advanced observability
  -----------------------------------------------------------------------

Do not adopt all technologies in advance. PostgreSQL can support the
initial ERP and AI retrieval needs. A dedicated vector database, Redis,
Kafka, distributed SQL, or Kubernetes should be introduced only when
there is a concrete requirement.

------------------------------------------------------------------------

## 11. Security and enterprise readiness

Security is part of the foundation, not a final phase.

Minimum foundations: - OIDC-based authentication. - Role-based
permissions initially. - Tenant-aware data access. - Tenant isolation
tests. - Input validation. - Secure secret management. - Audit trails
for important operations. - Rate limiting for exposed APIs. - Encryption
in transit and at rest through deployment infrastructure. - Backup and
restore procedures. - Explicit approval and segregation-of-duties
controls for sensitive workflows.

Later capabilities: - Attribute-based access control. - Field-level
permissions. - SSO and MFA policies. - Advanced audit exports. - Data
retention policies. - High availability and disaster recovery. -
Security testing and external review.

------------------------------------------------------------------------

## 12. Open-source strategy

Proposed core licence: **Apache License 2.0**.

Reasons: - Permissive adoption. - Commercial use and extension are
allowed. - Patent grant provisions. - Familiarity for many developers
and companies.

Trade-off: companies may build proprietary hosted or extended products
on top of the core.

Potential business model: - Free self-hosted open-source ERP. - Paid
managed cloud. - Enterprise support. - Implementation and migration
services. - Optional paid industry extensions. - Optional managed AI
usage. - Training and certification.

Do not make basic ERP operations dependent on paid AI access.

Before the first public release: - Confirm the licence. - Add a
contribution policy. - Define code of conduct. - Document security
reporting. - Add dependency and licence checks. - Avoid copying
proprietary ERP code or documentation.

------------------------------------------------------------------------

## 13. Implementation roadmap

The schedule is an indicative planning sequence for one developer, not a
delivery guarantee. ERP accounting, inventory valuation, localisation,
security, and manufacturing can take substantial additional time.

### Phase 0 --- Understand and plan

-   Learn the basic ERP concepts needed for the first workflow.
-   Read about procurement, purchase orders, goods receipts, warehouses,
    stock ledgers, and idempotency.
-   Write initial ADRs.
-   Define the first workflow and acceptance criteria.
-   Establish coding, testing, and documentation conventions.

### Phase 1 --- Platform foundation

-   Create repository and Rust workspace.
-   Create Axum application.
-   Configure PostgreSQL and SQLx.
-   Add migrations.
-   Add structured errors and logging.
-   Add tenant and company foundations.
-   Add authentication integration.
-   Add basic permissions.
-   Add audit foundations.
-   Create React application shell.
-   Add Docker Compose for local development.

### Phase 2 --- Procurement-to-inventory vertical slice

-   Product CRUD.
-   Supplier CRUD.
-   Warehouse setup.
-   Purchase order creation.
-   Purchase order status transitions.
-   Goods receipt.
-   Stock movement ledger.
-   Stock balance projection.
-   Idempotent receipt handling.
-   Basic dashboard and screens.
-   Integration tests.

### Phase 3 --- Finance and sales foundations

-   Chart of accounts.
-   Fiscal periods.
-   Journal entries and lines.
-   Posting and reversal rules.
-   Customer and sales order workflows.
-   Invoice and payment foundations.
-   Procurement/inventory/finance integration.

### Phase 4 --- AI foundation

-   Python AI service.
-   Provider abstraction.
-   Model configuration.
-   Authenticated read-only ERP tools.
-   AI chat UI.
-   Conversation persistence.
-   Tool execution logs.
-   Permission tests.
-   Evaluation dataset.

### Phase 5 --- Governed AI workflows

-   Inventory insights.
-   Supplier comparisons.
-   Draft purchase orders.
-   Approval integration.
-   Document extraction.
-   Forecasting experiments.
-   AI evaluation and monitoring.

### Phase 6 --- Broader ERP

-   Manufacturing and bills of materials.
-   Production orders.
-   Advanced inventory valuation.
-   Advanced finance and localisation.
-   Workflow configuration.
-   Integration framework.
-   HR and logistics as product priorities justify.
-   WebAssembly extension runtime.
-   Deployment and operational hardening.

------------------------------------------------------------------------

## 14. First implementation milestone

### Milestone: Procurement → Inventory

Build one end-to-end workflow that works without AI.

A user should be able to: 1. Create a company. 2. Create a warehouse. 3.
Create products. 4. Register a supplier. 5. Create a purchase order. 6.
Receive goods against that purchase order. 7. View updated stock. 8.
Inspect the stock movement history.

### Acceptance criteria

The milestone is complete only when: - The workflow works through the
frontend and API. - The database stores the business records
correctly. - The goods receipt updates inventory transactionally. -
Repeating the same request cannot create duplicate stock. - Failed
operations leave no partial business state. - Tenant A cannot access
Tenant B's records. - Stock movement history is preserved. - Automated
integration tests cover the full workflow. - The project can be started
locally using documented instructions.

### Indicative first four weeks

  Week   Focus
  ------ ------------------------------------------------------------------
  1      Repository, Rust workspace, Axum, PostgreSQL, migrations
  2      Tenancy, company, products, suppliers, authentication foundation
  3      Warehouses, purchase orders, goods receipts
  4      Stock ledger, frontend workflow, idempotency, integration tests

The first milestone is deliberately not an AI agent. AI should be added
after the underlying business operations are reliable and exposed
through explicit, tested APIs.

------------------------------------------------------------------------

## 15. Engineering trade-offs to keep visible

  -----------------------------------------------------------------------
  Choice                  Benefit                 Cost / trade-off
  ----------------------- ----------------------- -----------------------
  Rust backend            Strong types, memory    Learning curve and
                          safety, performance     slower early iteration

  Modular monolith        Simple deployment and   Less independent
                          transactions            scaling

  PostgreSQL              Mature transactions and Requires disciplined
                          relational integrity    schema/query design

  Python AI service       Strong AI/ML ecosystem  Additional service and
                                                  contract boundary

  React + TypeScript      Mature frontend         Separate language and
                          ecosystem               toolchain

  pgvector initially      Fewer infrastructure    Less specialised than
                          dependencies            dedicated vector
                                                  systems

  Database-backed jobs    Simple operations       Limited throughput
  initially                                       compared with dedicated
                                                  brokers

  WebAssembly later       Sandboxed extensions    Runtime and capability
                                                  design complexity

  Apache-2.0              Low-friction adoption   Proprietary forks are
                                                  possible

  Human approval for      Safer business          Less autonomy
  consequential AI        operations              
  actions                                         
  -----------------------------------------------------------------------

------------------------------------------------------------------------

## 16. How I want Claude to help me build this

Claude should act as a **senior software architect, Rust mentor, ERP
domain tutor, reviewer, and pair programmer**.

I do not want Claude to generate the entire ERP in one response or
create a large amount of code that I cannot understand.

For every implementation task, Claude should follow this process:

### Step 1 --- Explain before coding

Before writing code, explain: - What we are building. - Why it is needed
in an ERP. - Which business problem it solves. - How it fits into the
architecture. - Which concepts and technologies are involved. - What
assumptions are being made.

Use a small concrete business example where possible.

### Step 2 --- Design the change

Show: - The files to create or modify. - The data model. - The API or
interface. - The business rules. - The database changes. - The security
implications. - The tests required.

Explain important alternatives and why the chosen approach is
appropriate.

### Step 3 --- Implement incrementally

-   Work in small, reviewable steps.
-   Do not generate the entire module at once.
-   Explain unfamiliar Rust concepts.
-   Prefer readable code over clever abstractions.
-   Avoid unnecessary dependencies.
-   Follow the existing architecture.
-   Do not silently change previous architectural decisions.

### Step 4 --- Explain the code

For each important file or code section, explain: - Its
responsibility. - How data flows through it. - Why the types and
abstractions exist. - How errors are handled. - How database
transactions work. - How security and tenant isolation are enforced.

Do not explain every obvious syntax detail unless I ask. Focus on the
concepts that help me understand and maintain the system.

### Step 5 --- Test and verify

For every feature: - Add unit tests for business rules. - Add
integration tests for database workflows. - Test invalid inputs and
failure cases. - Test permissions and tenant isolation. - Test duplicate
requests and retry behaviour where relevant. - Run formatting, linting,
and tests. - Explain what each test proves.

Never claim that code works unless the relevant checks were actually run
or clearly state that they have not been run.

### Step 6 --- Review and teach

At the end of each task, provide: 1. What was built. 2. Important
concepts learned. 3. Files changed. 4. Commands to run. 5. Tests and
their results. 6. Known limitations. 7. The next smallest logical task.

Ask me short knowledge-check questions occasionally so I can verify that
I understand the system. Do not turn every implementation step into a
quiz.

### Step 7 --- Keep project documentation current

Update relevant documentation when architecture or behaviour changes: -
`README.md` - `docs/architecture/` - `docs/decisions/` -
`docs/domains/` - `docs/development/`

Create an ADR for material architectural decisions. Never silently
contradict this project brief; explain the reason and ask before making
a major change.

------------------------------------------------------------------------

## 17. Instructions for Claude: working agreement

Use the following as the default working agreement:

> You are helping me build Atlas ERP, an open-source, AI-native ERP
> platform. I am a solo developer and I want to understand the
> engineering and ERP concepts while building it.
>
> Act as a senior software architect, Rust mentor, ERP domain tutor, and
> pair programmer.
>
> Follow the architecture and product principles in this document. The
> initial backend is a Rust modular monolith using Axum, Tokio, SQLx,
> and PostgreSQL. The frontend is React and TypeScript. AI/ML
> capabilities will use a separate Python service. Rust owns all
> authoritative business rules, permissions, validation, and
> transactional writes.
>
> Do not attempt to build the entire ERP at once. Work in small,
> verifiable increments. Begin with the procurement-to-inventory
> vertical slice. Explain the business problem, design, files, data
> model, implementation, tests, and trade-offs before and while coding.
>
> Do not introduce microservices, Kubernetes, Kafka, distributed SQL, or
> other operational complexity without a concrete requirement. Do not
> add dependencies without explaining why they are needed.
>
> Never let an LLM bypass Rust validation, permissions, approvals, or
> database constraints. Never give the AI service unrestricted database
> write access.
>
> Preserve tenant isolation, transaction correctness, idempotency,
> auditability, and testability. Do not silently change architecture or
> scope.
>
> After each task, summarise what changed, explain the concepts I should
> understand, list commands and test results, state limitations, and
> propose the next smallest task. If a requirement is ambiguous, ask one
> focused question rather than inventing business rules.

------------------------------------------------------------------------

## 18. First prompt to give Claude

After creating the repository and placing this document at the project
root as `PROJECT_BLUEPRINT.md`, give Claude this prompt:

``` text
Read PROJECT_BLUEPRINT.md completely.

I want to start building Atlas ERP from the beginning. Do not generate the entire application.

First, help me understand the architecture and prepare Phase 0 and Phase 1.

Start by:
1. Explaining the initial procurement-to-inventory business workflow and its ERP concepts.
2. Proposing the initial repository structure and Rust workspace.
3. Identifying the minimum dependencies and explaining why each is needed.
4. Creating an implementation plan broken into small tasks.
5. Defining the first task and its acceptance criteria.

Do not start writing large amounts of code until you have explained the design and I understand the first task.

For each subsequent task, teach me the relevant concepts, implement incrementally, run or explain tests, and keep the project documentation up to date.
```

------------------------------------------------------------------------

## 19. Definition of success

The first meaningful success is not a large number of modules or an
impressive AI demo.

It is a small but trustworthy ERP workflow where a business can create a
purchase order, receive goods, update stock exactly once, and inspect
the history---with tenant isolation and automated tests.

Once that foundation exists, the AI layer can safely make the workflow
more intelligent.

**Build the business engine first. Build the intelligence on top of
it.**
