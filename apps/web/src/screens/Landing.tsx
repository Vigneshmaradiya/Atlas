import { useEffect } from 'react'
import { Link, useLocation, useNavigate } from 'react-router'
import { INSTALL_CMD, INSTALL_DOC, REPO, USER_GUIDE } from '@/screens/auth/install'
import { PublicFooter, PublicHeader, useSignup } from '@/screens/public/Public'
import { CHAINS } from '@/screens/public/status'

// The public front page, shown to signed-out visitors: what Atlas is, four things it does, how to run it. The status of each
// module lives on /product and what is not built on /roadmap (src/screens/public/status.ts). No metrics, quotes, logos,
// compliance or comparison claims: none exist. Design direction 2 (ADR 0034): a dark warm hero, the optional assistant as its visual,
// real screenshots of the demo data.
const CAPABILITIES = [
  { id: 'buy', title: 'Buy with a second pair of eyes.', text: 'A purchase order is approved by someone other than its author, by your own steps and amounts. Goods are received in part or in full, and the stock and the ledger follow.',
    img: '/landing/purchase-order.jpg', alt: 'A partly received purchase order: the receipts posted against it, a reversal action, and the journal entry it led to' },
  { id: 'stock', title: 'Stock that cannot be quietly edited.', text: 'Every movement is a row in an append-only ledger. A mistake is reversed, never erased, and reorder levels raise an alert before you run out.',
    img: '/landing/stock.jpg', alt: 'The movement ledger of one product: each receipt and issue with the stock after it' },
  { id: 'sell', title: 'Quote to cash in one chain.', text: 'A quotation becomes a sales order with a credit-limit check, then a delivery, an invoice and a receipt. Each document links to the one before.',
    img: '/landing/invoice.jpg', alt: 'The customer invoices list: each invoice with its customer, the sales order it bills, its dates and total' },
  { id: 'books', title: 'The books, and how the business is doing.', text: 'Invoices and receipts post to the ledger. Trial balance, profit and loss, balance sheet, aging and a control tower read from the same posted entries.',
    img: '/landing/control-tower.jpg', alt: 'The control tower: revenue, expenses and net result for the last 30 days, each with its change on the previous 30 days' },
]
const START = [
  { h: 'Install', p: 'One Compose file starts Postgres, the API, the worker and the web app.' },
  { h: 'Create your organisation', p: 'One script makes it, with the standard roles and a first administrator.' },
  { h: 'Import your data', p: 'Suppliers, products and customers from CSV, checked row by row first.' },
  { h: 'Place the first order', p: 'Raise a purchase order, have a colleague approve it, receive it.' },
]
// Addresses that used to be sections of this page now live on their own pages.
const MOVED: Record<string, string> = { '#modules': '/product', '#chain': '/product', '#rules': '/product', '#roadmap': '/roadmap', '#setup': '/docs' }

export default function Landing() {
  const { open, start, signIn } = useSignup()
  const { hash } = useLocation()
  const navigate = useNavigate()
  useEffect(() => { if (MOVED[hash]) navigate(MOVED[hash], { replace: true }) }, [hash, navigate])
  return (
    <div className="landing">
      <div className="stage">
        <PublicHeader open={open} start={start} />
        <section className="hero container">
          <div className="hero-text">
            <h1>One record for buying, stock,<span> selling and the books.</span></h1>
            <p className="lead">Atlas is an open-source ERP you run yourself, built to cover the same ground as the large suites over time.</p>
            <div className="actions">
              {open ? (
                <>
                  <button type="button" className="btn btn-light" onClick={start}>Create your organisation</button>
                  <button type="button" className="btn btn-glass" onClick={signIn}>Sign in</button>
                  <a className="btn btn-glass" href={INSTALL_DOC}>Run it yourself</a>
                </>
              ) : (
                <>
                  <a className="btn btn-light" href={INSTALL_DOC}>Run it yourself</a>
                  <button type="button" className="btn btn-glass" onClick={signIn}>Sign in</button>
                </>
              )}
            </div>
            <ul className="trust" aria-label="What is true of Atlas">
              <li>Open source, Apache-2.0</li>
              <li>Self-hostable with one Compose file</li>
              <li>AI is optional and off by default</li>
              <li>No credit card: it is free</li>
            </ul>
            <p className="note">Early stage. Not yet declared ready for production use. <Link to="/product">See what works today</Link>.</p>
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
        <section className="container proof" aria-labelledby="proof-h">
          <h2 id="proof-h">Every document leads to the next.</h2>
          <p className="intro">A goods receipt moves stock and posts to the ledger. An invoice follows from a delivery. Nothing is typed twice, and nothing is erased.</p>
          <div className="chains">
            {CHAINS.map((c) => (
              <ol key={c.title} aria-label={c.title}>{c.steps.map((s, i) => <li key={i}>{s.label}</li>)}</ol>
            ))}
          </div>
        </section>

        <section id="capabilities" className="container" aria-labelledby="cap-h">
          <h2 id="cap-h">What it does, on the real screens.</h2>
          <ul className="caps">
            {CAPABILITIES.map((c) => (
              <li key={c.id}>
                <figure><img src={c.img} width={1440} height={868} alt={c.alt} loading="lazy" /></figure>
                <h3>{c.title}</h3>
                <p>{c.text}</p>
              </li>
            ))}
          </ul>
          <p className="more">Captured from demo data. <Link to="/product">Module by module, with honest labels</Link>.</p>
        </section>

        <section id="start" className="container" aria-labelledby="start-h">
          <h2 id="start-h">Run it yourself in an afternoon.</h2>
          <ol className="start">
            {START.map((s, i) => <li key={s.h}><span className="n" aria-hidden>{i + 1}</span><h3>{s.h}</h3><p>{s.p}</p></li>)}
          </ol>
          <p className="more"><code>{INSTALL_CMD}</code></p>
          <p className="more"><a href={INSTALL_DOC}>Install guide</a> &middot; <a href={USER_GUIDE}>User guide</a> &middot; <Link to="/roadmap">Roadmap</Link> &middot; <a href={REPO}>Source</a></p>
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

      <PublicFooter />
    </div>
  )
}
