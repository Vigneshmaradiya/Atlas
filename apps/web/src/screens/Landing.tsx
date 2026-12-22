import { useQuery } from '@tanstack/react-query'
import { useNavigate } from 'react-router'
import { api } from '@/api/client'
import { beginSignIn } from '@/auth-client'
import '@/landing.css'
import { LogoMark } from '@/shell/Logo'
import { INSTALL_DOC, REPO } from '@/screens/auth/install'

// The public front page, shown to signed-out visitors. Facts here are what is merged on main today; the roadmap
// separates what is built from what is planned (ADR 0014, docs/strategy/roadmap.md). No metrics, quotes, logos,
// compliance or comparison claims: none exist. Keep README.md and this list in step.
// Design direction 2 (ADR 0063): a dark warm hero with a green-to-orange mesh made in CSS, the optional assistant as the hero visual,
// and real screenshots of the demo data. The trust row lists only facts that are true of Atlas.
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
  { h: 'Create your organisation', p: 'Run one script (or, where the installation allows it, sign up in the browser): the organisation gets its own address, the standard roles and a first administrator, then the setup wizard makes the company.' },
  { h: 'Import your data', p: 'Bring suppliers, products and customers in from CSV, checked row by row before anything is written.' },
  { h: 'Place the first order', p: 'Raise a purchase order, have a colleague approve it, receive it, and watch stock and the ledger follow.' },
]
const PLANNED = ['Workflow designer', 'Localisation packs, one country at a time', 'Tax engine and banking', 'HR and payroll', 'Maintenance (no code yet)', 'Industry packs']

export default function Landing() {
  const navigate = useNavigate()
  // Closed unless the server says open. While loading or failing we assume closed: never offer a button that may lead nowhere.
  const cfg = useQuery({ queryKey: ['signup-config'], retry: false, queryFn: async () => (await api.GET('/signup/config')).data ?? null })
  const open = cfg.data?.open === true
  const start = () => navigate('/signup')
  return (
    <div className="landing">
      <div className="stage">
        <header className="container nav">
          <a className="mark" href="/"><LogoMark />Atlas</a>
          <nav aria-label="Page"><ul>
            <li><a href="#dashboards">Screens</a></li>
            <li><a href="#modules">Modules</a></li>
            <li><a href="#chain">Document chain</a></li>
            <li><a href="#setup">Set up</a></li>
            <li><a href="#rules">Rules</a></li>
            <li><a href="#roadmap">Roadmap</a></li>
          </ul></nav>
          {open
            ? <button type="button" className="btn btn-glass nav-cta" onClick={start}>Get started free</button>
            : <a className="btn btn-glass nav-cta" href={INSTALL_DOC}>Run it yourself</a>}
        </header>

        <section className="hero container">
          <div className="hero-text">
            <h1>One record for buying, stock,<span> selling and the books.</span></h1>
            <p className="lead">Atlas is an open-source ERP you run yourself, built to cover the same ground as the large suites over time.</p>
            <div className="actions">
              {open ? (
                <>
                  <button type="button" className="btn btn-light" onClick={start}>Create your organisation</button>
                  <button type="button" className="btn btn-glass" onClick={() => beginSignIn(navigate)}>Sign in</button>
                  <a className="btn btn-glass" href={INSTALL_DOC}>Run it yourself</a>
                </>
              ) : (
                <>
                  <a className="btn btn-light" href={INSTALL_DOC}>Run it yourself</a>
                  <button type="button" className="btn btn-glass" onClick={() => beginSignIn(navigate)}>Sign in</button>
                </>
              )}
            </div>
            <ul className="trust" aria-label="What is true of Atlas">
              <li>Open source, Apache-2.0</li>
              <li>Self-hostable with one Compose file</li>
              <li>AI is optional and off by default</li>
              <li>No credit card: it is free</li>
            </ul>
            <p className="note">Early stage. Not yet declared ready for production use.</p>
          </div>
          <figure className="composer-shot">
            <div className="composer" role="img" aria-label="An illustration of the optional Ask Atlas assistant: a question box with data-source chips">
              <p className="q">Which products are below their reorder level?</p>
              <div className="row">
                <span className="chips"><span>Purchasing</span><span>Stock</span><span>Finance</span></span>
                <span className="send" aria-hidden>&crarr;</span>
              </div>
            </div>
            <details className="reasoning">
              <summary>How it answers</summary>
              <ol>
                <li>It uses read-only lookups, the same ones the screens use.</li>
                <li>It sees only what the person asking is allowed to see.</li>
                <li>It lists every lookup it made, and it never changes data.</li>
              </ol>
            </details>
            <figcaption>The optional Ask Atlas assistant. Off until an administrator turns it on. An illustration, not a recording.</figcaption>
          </figure>
        </section>
      </div>

      <main>
        <section id="dashboards" className="container centered shots-section">
          <h2>Dashboards when needed, not by default.</h2>
          <p className="intro">Home shows what needs attention, and the control tower shows how the business is doing. These are the live screens, captured from the demo data that ships with Atlas.</p>
          <div className="shots">
            <figure className="shot-main"><img src="/landing/control-tower.jpg" width={1200} height={723} alt="The control tower: revenue, expenses and net result for the last 30 days, each with its change on the previous 30 days" loading="lazy" /><figcaption>Control tower</figcaption></figure>
            <figure><img src="/landing/home.jpg" width={1200} height={723} alt="Home: a greeting, the Ask Atlas box, key figures and what needs attention" loading="lazy" /><figcaption>Home</figcaption></figure>
            <figure><img src="/landing/aging.jpg" width={1200} height={723} alt="Receivables and payables aging as rings in shades of one colour" loading="lazy" /><figcaption>Receivables and payables aging</figcaption></figure>
          </div>
        </section>

        <section id="modules" className="container">
          <h2>What works today.</h2>
          <p className="intro">Working means built and covered by automated tests. Foundation means a first slice whose domain rules are neutral defaults, still awaiting an expert reviewer.</p>
          <ul className="lp-grid">
            {MODULES.map((m) => (
              <li key={m.name}>
                <div className="card-head"><h3>{m.name}</h3><span className={`chip ${m.status === 'Working' ? 'is-live' : 'is-found'}`}>{m.status}</span></div>
                <p>{m.text}</p>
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

      <section className="cta-band">
        <div className="container">
          <h2>Run your whole business from one record.</h2>
          <p>Free and open source. Install it on your own server{open ? ', or create an organisation in the browser' : ''}.</p>
          <div className="actions">
            {open
              ? <><button type="button" className="btn btn-light" onClick={start}>Get started free</button>
                <a className="btn btn-glass" href={INSTALL_DOC}>Install it yourself</a></>
              : <a className="btn btn-light" href={INSTALL_DOC}>Run it yourself</a>}
          </div>
        </div>
      </section>

      <footer>
        <div className="container">
          <p>Atlas ERP is open source under the Apache-2.0 licence.</p>
          <p><a href={REPO}>Source</a> &middot; <a href={`${REPO}/blob/main/docs/strategy/roadmap.md`}>Roadmap</a> &middot; <a href={`${REPO}/blob/main/CONTRIBUTING.md`}>Contribute</a></p>
        </div>
      </footer>
    </div>
  )
}
