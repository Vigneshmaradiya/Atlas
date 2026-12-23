import { doc, INSTALL_DOC, REPO, USER_GUIDE } from '@/screens/auth/install'
import { PublicPage } from './Public'

const GUIDE: [string, string, string][] = [
  ['getting-started.md', 'Getting started', 'Install, first sign-in and the setup checklist.'],
  ['concepts.md', 'Concepts', 'Organisation, company, roles, approvals, and why ledgers are only reversed.'],
  ['procure-to-pay.md', 'Procure to pay', 'Requisition to purchase order, receipt, supplier invoice and payment.'],
  ['stock.md', 'Stock', 'Warehouses, transfers, counts, reservations and reorder levels.'],
  ['quote-to-cash.md', 'Quote to cash', 'Quotation to sales order, delivery, invoice and receipt.'],
  ['finance.md', 'Finance and period close', 'Journals, periods, statements, tax, currencies and revaluation.'],
  ['controlling.md', 'Controlling', 'Cost centres, budgets and variance.'],
  ['manufacturing.md', 'Manufacturing', 'Bills of materials and production orders.'],
  ['reports-and-dashboards.md', 'Reports and dashboards', 'The report builder, pinned tiles, dashboards and the control tower.'],
  ['ask-atlas-and-glossary.md', 'Ask Atlas and the glossary', 'The optional assistant and your company’s terms.'],
  ['email-and-signatures.md', 'E-mail and signatures', 'Sending documents, printing, and signature lines.'],
  ['data-import-export.md', 'Data import and export', 'Bring data in from CSV and take it out.'],
  ['administration.md', 'Administration and security', 'Users, roles, workflows, modules, webhooks and the audit log.'],
  ['glossary.md', 'Glossary of ERP terms', 'Plain meanings of the words the screens use.'],
  ['faq.md', 'FAQ and troubleshooting', 'Why something is greyed out, refused or missing.'],
]

const OPS: [string, string, string][] = [
  ['operations/install.md', 'Install guide', 'Docker Compose, first administrator, backup and restore.'],
  ['operations/upgrades.md', 'Upgrades', 'How to move to a new version and roll back.'],
  ['operations/runbook.md', 'Runbook', 'Running Atlas day to day.'],
  ['operations/email.md', 'E-mail setup', 'Connect your own SMTP account.'],
  ['operations/audit-chain.md', 'Audit chain', 'Proving posted records were not altered.'],
  ['operations/capacity.md', 'Capacity', 'What was measured, and how.'],
]

const List = ({ items, base }: { items: [string, string, string][]; base: (p: string) => string }) => (
  <ul className="state-list">
    {items.map(([path, title, text]) => <li key={path}><div><h3><a href={base(path)}>{title}</a></h3><p>{text}</p></div></li>)}
  </ul>
)

/** Where the documentation lives. The pages are Markdown in the repository, so they are versioned with the code. */
export default function Docs() {
  return (
    <PublicPage title="Docs." lead="A user guide for the people who use Atlas, and operations guides for the people who run it. They live in the repository, next to the code they describe.">
      <section className="container split">
        <h2>User guide.</h2>
        <div>
          <p className="intro-line">Start with <a href={USER_GUIDE}>the guide index</a>. Every page says who does the task, the steps with the menu names as they appear, and the common mistakes.</p>
          <List items={GUIDE} base={(p) => doc(`user-guide/${p}`)} />
        </div>
      </section>
      <section className="container split">
        <h2>Run it yourself.</h2>
        <div>
          <p className="intro-line">Start with <a href={INSTALL_DOC}>the install guide</a>.</p>
          <List items={OPS} base={doc} />
        </div>
      </section>
      <section className="container">
        <p>Design decisions are recorded as <a href={doc('decisions/README.md')}>ADRs</a>. The source is on <a href={REPO}>GitHub</a>.</p>
      </section>
    </PublicPage>
  )
}
