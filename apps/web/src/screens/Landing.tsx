import { userManager } from '@/auth-client'
import '@/landing.css'
import { LogoMark } from '@/shell/Logo'

// The public front page, shown to signed-out visitors. Facts here are what Atlas does today; the roadmap
// separates what is built from what is planned (ADR 0014). No metrics, quotes or logos: none exist yet.
export default function Landing() {
  return (
    <div className="landing">
      <header className="container nav">
        <a className="mark" href="/"><LogoMark />Atlas</a>
        <nav aria-label="Page"><ul>
          <li><a href="#record">The record</a></li>
          <li><a href="#rules">Rules</a></li>
          <li><a href="#roadmap">Roadmap</a></li>
        </ul></nav>
      </header>

      <main>
        <section className="hero container">
          <div className="hero-text">
            <h1>Procurement and stock, on the record.</h1>
            <p className="lead">An open-source ERP that keeps every order, receipt and movement.</p>
            <button type="button" className="btn" onClick={() => void userManager.signinRedirect()}>Sign in</button>
          </div>
          <div className="shot">
            <img src="/shots/orders.png" width="2160" height="1350" alt="The Atlas purchase order list: numbers, suppliers, dates, status badges and totals, sortable by column." fetchPriority="high" />
          </div>
        </section>

        <section id="record" className="container split">
          <h2>Every change is signed.</h2>
          <ol className="trail">
            <li><h3>A draft is written</h3><p>One person lists what to buy and from whom.</p></li>
            <li><h3>A second person approves</h3><p>The author cannot approve their own order.</p></li>
            <li><h3>Goods arrive, in parts</h3><p>Each delivery is a receipt that cannot be edited afterwards.</p></li>
            <li><h3>Stock follows</h3><p>The ledger only grows. A mistake is reversed, never erased.</p></li>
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
          <h2>Built to be extended.</h2>
          <ul className="state-list">
            <li><span>Purchasing, receiving, stock and low-stock alerts</span><span className="chip is-live">Working</span></li>
            <li><span>Custom fields on your own documents</span><span className="chip is-next">Planned</span></li>
            <li><span>Multi-step approvals by amount or role</span><span className="chip is-next">Planned</span></li>
            <li><span>Signed webhooks and scoped API clients</span><span className="chip is-next">Planned</span></li>
          </ul>
        </section>
      </main>

      <footer>
        <div className="container">
          <p>Atlas ERP, open source under the Apache-2.0 licence.</p>
          <p>Sign in with your organisation account.</p>
        </div>
      </footer>
    </div>
  )
}
