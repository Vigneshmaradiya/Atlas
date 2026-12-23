import { doc } from '@/screens/auth/install'
import { PublicPage, StatusChip } from './Public'
import { PLANNED } from './status'

/** What is not built, said plainly, and what would turn a Foundation label into Working. */
export default function Roadmap() {
  return (
    <PublicPage title="Planned, and said plainly." lead="What has no code yet, and what a first slice still needs. There are no dates: correctness and reviewers set the pace.">
      <section className="container split">
        <h2>Not built yet.</h2>
        <ul className="state-list">
          {PLANNED.map((p) => (
            <li key={p.name}><div><h3>{p.name}</h3><p>{p.text}</p></div><StatusChip status="Planned" /></li>
          ))}
        </ul>
      </section>

      <section className="container split">
        <h2>From Foundation to Working.</h2>
        <div className="prose">
          <p>Finance, tax, stock valuation, multi-currency, controlling and manufacturing carry the Foundation label because their rules are neutral defaults. They move to Working when a qualified reviewer for each (an accountant, a tax adviser, a production planner) reads the decision record, signs it, and the rules are adjusted to what they find. That is a people problem, not a coding one, and it is why the label stays until it happens.</p>
          <p><a href={doc('decisions/0013-finance-domain-review.md')}>Finance domain review</a> &middot; <a href={doc('decisions/0012-sap-style-module-map.md')}>Module map</a></p>
        </div>
      </section>

      <section className="container split">
        <h2>What Atlas does not claim.</h2>
        <ul className="plain">
          <li>No certification, audit acceptance or legal compliance in any country.</li>
          <li>No statement that any country’s accounting, tax, e-invoicing or payroll rules are met.</li>
          <li>No performance or scale figures that were not measured and published with their method.</li>
          <li>No statement that the AI assistant is accurate beyond what its tests show. It is optional and never writes data.</li>
        </ul>
      </section>

      <section className="container">
        <p>The full plan, with sizes and dependencies, is in the repository: <a href={doc('strategy/roadmap.md')}>roadmap</a>, <a href={doc('strategy/product-plan.md')}>product plan</a> and <a href={doc('strategy/ship-plan.md')}>ship plan</a>.</p>
      </section>
    </PublicPage>
  )
}
