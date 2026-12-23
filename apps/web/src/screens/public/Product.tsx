import { Link } from 'react-router'
import { doc } from '@/screens/auth/install'
import { PublicPage, StatusChip } from './Public'
import { CHAINS, MODULES } from './status'

/** What works today, module by module, with the label each one has earned. The words live in status.ts. */
export default function Product() {
  return (
    <PublicPage title="What works today." lead="Every module, what it does now, what it does not, and why it carries the label it does.">
      <section className="container">
        <h2>How to read the labels.</h2>
        <dl className="legend">
          <div><dt><StatusChip status="Working" /></dt><dd>Built and covered by automated tests, with no unreviewed domain rules waiting on an expert.</dd></div>
          <div><dt><StatusChip status="Foundation" /></dt><dd>Built and tested, but a first slice: its rules are neutral defaults that no accountant, tax adviser or other qualified reviewer has signed off, or its decision record says it is a first version.</dd></div>
          <div><dt><StatusChip status="Planned" /></dt><dd>No code yet. See the <Link to="/roadmap">roadmap</Link>.</dd></div>
        </dl>
        <p className="note">Atlas is early. It is not yet declared ready for production business operations, and it makes no claim of certification or legal compliance in any country.</p>
      </section>

      <section className="container" aria-labelledby="modules-h">
        <h2 id="modules-h">Modules.</h2>
        <ul className="mod-list">
          {MODULES.map((m) => (
            <li key={m.id} id={m.id}>
              <div className="card-head"><h3>{m.name}</h3><StatusChip status={m.status} /></div>
              <p>{m.text}</p>
              <p><strong>Not yet.</strong> {m.limits}</p>
              <p><strong>Why {m.status}.</strong> {m.why}{m.adr && <> <a href={doc(m.adr)}>The decision record</a>.</>}</p>
            </li>
          ))}
        </ul>
      </section>

      <section className="container split" aria-labelledby="chain-h">
        <h2 id="chain-h">Every document leads to the next.</h2>
        <div className="chains">
          {CHAINS.map((c) => (
            <div key={c.title} className="chain">
              <h3>{c.title}</h3>
              <ol>{c.steps.map((s, i) => <li key={i}>{s.label}</li>)}</ol>
            </div>
          ))}
          <p>A second person approves an order, a receipt cannot be edited, and a mistake is reversed, never erased. The finance steps carry the Foundation label above.</p>
        </div>
      </section>

      <section className="container" aria-labelledby="rules-h">
        <h2 id="rules-h">Rules the database enforces.</h2>
        <ul className="panels">
          <li><h3>Organisations never see each other.</h3><p>Row-level security keeps every tenant apart in the database itself, not only in application code.</p></li>
          <li><h3>Money is exact.</h3><p>Amounts and quantities are decimals end to end, never floating point.</p></li>
          <li><h3>Every action is checked.</h3><p>The interface hides what you cannot do. The server decides what you may, and every change writes an audit entry in the same transaction.</p></li>
        </ul>
      </section>
    </PublicPage>
  )
}
