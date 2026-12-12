import { useNavigate } from 'react-router'
import { beginSignIn } from '@/auth-client'
import '@/landing.css'
import { LogoMark } from '@/shell/Logo'

// The public front page, shown to signed-out visitors. Facts here are what is merged on main today; the roadmap
// separates what is built from what is planned (ADR 0014, docs/strategy/roadmap.md). No metrics, quotes, logos,
// compliance or comparison claims: none exist. Keep README.md and this list in step.
const REPO = 'https://github.com/Vigneshmaradiya/atlas'
type Status = 'Working' | 'Foundation'
const MODULES: { name: string; text: string; status: Status }[] = [
  { name: 'Procure', text: 'Requisitions, purchase orders with a second-person approval, partial goods receipts and suppliers.', status: 'Working' },
  { name: 'Stock', text: 'An append-only movement ledger, warehouses, transfers, counts, reservations, reorder levels and alerts.', status: 'Working' },
  { name: 'Sell', text: 'Customers, quotations, sales orders with a credit-limit check, and deliveries that move stock. No invoicing yet.', status: 'Foundation' },
  { name: 'Finance', text: 'Chart of accounts, periods, journals with reversal, trial balance, supplier invoices with three-way match, payments.', status: 'Foundation' },
  { name: 'Controlling', text: 'Cost centres, a journal dimension, budgets, and variance reports against them.', status: 'Foundation' },
  { name: 'Manufacturing', text: 'Bills of materials, production orders, backflush completion and reversal, component shortages.', status: 'Foundation' },
  { name: 'Data import', text: 'Guided CSV import for suppliers, products, customers and unit conversions, with a dry run and an error report.', status: 'Foundation' },
  { name: 'AI assistant', text: 'Off by default. Answers questions with read-only tools and the asker’s own permissions. It never writes.', status: 'Foundation' },
]
const CHAINS: { title: string; note?: string; steps: { label: string; planned?: boolean }[] }[] = [
  { title: 'Procure to pay', steps: [{ label: 'Requisition' }, { label: 'Purchase order' }, { label: 'Goods receipt' }, { label: 'Supplier invoice' }, { label: 'Payment' }, { label: 'Ledger' }] },
  { title: 'Quote to cash', note: 'Built up to delivery. Invoicing and receipts are planned.', steps: [{ label: 'Quotation' }, { label: 'Sales order' }, { label: 'Delivery' }, { label: 'Invoice', planned: true }, { label: 'Receipt', planned: true }] },
]
const SETUP = [
  { h: 'Install', p: 'One Compose file starts Postgres, the API, the worker and the web app. Sign-in is built in, so there is no separate identity service to run. A script writes the random secrets and the signing key.' },
  { h: 'Create your organisation', p: 'Sign up in the browser (or run one script): the organisation gets its own address, the standard roles and a first administrator, then the setup wizard makes the company.' },
  { h: 'Import your data', p: 'Bring suppliers, products and customers in from CSV, checked row by row before anything is written.' },
  { h: 'Place the first order', p: 'Raise a purchase order, have a colleague approve it, receive it, and watch stock and the ledger follow.' },
]
const SHOTS = [
  { src: '/shots/stock.png', alt: 'The Atlas warehouse overview with the Inventory menu open.', cap: 'Stock overview' },
  { src: '/shots/trial-balance.png', alt: 'The Atlas trial balance page with the Finance menu open.', cap: 'Trial balance' },
  { src: '/shots/production.png', alt: 'The Atlas production orders page with the Manufacturing menu open.', cap: 'Production orders' },
]
const PLANNED = ['Workflow designer', 'Localisation packs, one country at a time', 'Tax engine and banking', 'HR and payroll', 'Maintenance', 'Industry packs']

export default function Landing() {
  const navigate = useNavigate()
  return (
    <div className="landing">
      <header className="container nav">
        <a className="mark" href="/"><LogoMark />Atlas</a>
        <nav aria-label="Page"><ul>
          <li><a href="#modules">Modules</a></li>
          <li><a href="#chain">Document chain</a></li>
          <li><a href="#setup">Set up</a></li>
          <li><a href="#rules">Rules</a></li>
          <li><a href="#roadmap">Roadmap</a></li>
        </ul></nav>
      </header>

      <main>
        <section className="hero container">
          <div className="hero-text">
            <h1>One record for buying, stock, selling and the books.</h1>
            <p className="lead">Atlas is an open-source ERP you run yourself, built to cover the same ground as the large suites over time.</p>
            <div className="actions">
              <button type="button" className="btn" onClick={() => beginSignIn(navigate)}>Sign in</button>
              <button type="button" className="btn btn-ghost" onClick={() => navigate('/signup')}>Create your organisation</button>
              <a className="btn btn-ghost" href={`${REPO}/blob/main/docs/operations/install.md`}>Run it yourself</a>
            </div>
            <p className="note">Early stage. Not yet declared ready for production use.</p>
          </div>
          <div className="shot">
            <img src="/shots/home.png" width="1440" height="900" alt="The Atlas home page: counts of orders to approve and goods to receive, the buy-to-pay and quote-to-deliver flow, and a menu of every module." fetchPriority="high" />
          </div>
        </section>

        <section id="modules" className="container">
          <h2>What works today.</h2>
          <p className="intro">Working means built and covered by automated tests. Foundation means a first slice whose domain rules are neutral defaults, still awaiting an expert reviewer.</p>
          <ul className="grid">
            {MODULES.map((m) => (
              <li key={m.name}>
                <div className="card-head"><h3>{m.name}</h3><span className={`chip ${m.status === 'Working' ? 'is-live' : 'is-found'}`}>{m.status}</span></div>
                <p>{m.text}</p>
              </li>
            ))}
          </ul>
          <ul className="gallery">
            {SHOTS.map((s) => (
              <li key={s.src}>
                <figure>
                  <img src={s.src} width="1440" height="900" alt={s.alt} loading="lazy" decoding="async" />
                  <figcaption>{s.cap}, a new organisation with no data yet</figcaption>
                </figure>
              </li>
            ))}
          </ul>
        </section>

        <section id="chain" className="container split">
          <h2>Every document leads to the next.</h2>
          <div className="chains">
            {CHAINS.map((c) => (
              <div key={c.title} className="chain">
                <h3>{c.title}</h3>
                <ol>
                  {c.steps.map((s) => (
                    <li key={s.label} className={s.planned ? 'is-planned' : undefined}>
                      {s.label}{s.planned && <span className="chip is-next">Planned</span>}
                    </li>
                  ))}
                </ol>
                {c.note && <p>{c.note}</p>}
              </div>
            ))}
            <p>A second person approves an order, a receipt cannot be edited, and a mistake is reversed, never erased.</p>
          </div>
        </section>

        <section id="setup" className="container split">
          <h2>Set up in an afternoon.</h2>
          <ol className="trail">
            {SETUP.map((s) => <li key={s.h}><h3>{s.h}</h3><p>{s.p}</p></li>)}
          </ol>
        </section>

        <section id="rules" className="container">
          <h2>Rules the database enforces.</h2>
          <ul className="panels">
            <li><h3>Organisations never see each other.</h3><p>Row-level security keeps every tenant apart in the database itself, not only in application code.</p></li>
            <li><h3>Money is exact.</h3><p>Amounts and quantities are decimals end to end, never floating point.</p></li>
            <li><h3>Every action is checked.</h3><p>The interface hides what you cannot do. The server decides what you may.</p></li>
          </ul>
        </section>

        <section id="roadmap" className="container split">
          <h2>Planned, and said plainly.</h2>
          <ul className="state-list">
            {PLANNED.map((p) => <li key={p}><span>{p}</span><span className="chip is-next">Planned</span></li>)}
          </ul>
        </section>
      </main>

      <footer>
        <div className="container">
          <p>Atlas ERP is open source under the Apache-2.0 licence.</p>
          <p><a href={REPO}>Source</a> &middot; <a href={`${REPO}/blob/main/docs/strategy/roadmap.md`}>Roadmap</a> &middot; <a href={`${REPO}/blob/main/CONTRIBUTING.md`}>Contribute</a></p>
        </div>
      </footer>
    </div>
  )
}
