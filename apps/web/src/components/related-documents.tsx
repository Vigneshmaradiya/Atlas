import { Link } from 'react-router'
import { StatusBadge } from '@/components/page'

export type RelatedDoc = { kind: string; label: string; to: string; status?: string }

function Group({ title, docs }: { title: string; docs: RelatedDoc[] }) {
  return (
    <div className="min-w-0 flex-1 space-y-1.5">
      <h3 className="text-xs font-medium text-muted-foreground">{title}</h3>
      {docs.length === 0 ? <p className="text-sm text-muted-foreground">None</p> : (
        <ul className="space-y-1 text-sm">
          {docs.map((d) => (
            <li key={`${d.kind}-${d.to}-${d.label}`} className="flex flex-wrap items-center gap-2">
              <span className="text-xs text-muted-foreground">{d.kind}</span>
              <Link className="font-medium underline-offset-4 hover:underline" to={d.to}>{d.label}</Link>
              {d.status && <StatusBadge status={d.status} />}
            </li>
          ))}
        </ul>
      )}
    </div>
  )
}

/** The documents a record came from (before) and led to (after), each a link. Renders nothing when there are none. */
export function RelatedDocuments({ before = [], after = [] }: { before?: RelatedDoc[]; after?: RelatedDoc[] }) {
  if (before.length === 0 && after.length === 0) return null
  return (
    <section aria-labelledby="related-docs" className="space-y-3 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
      <h2 id="related-docs" className="text-base font-semibold">Related documents</h2>
      <div className="flex flex-wrap gap-6">
        <Group title="Came from" docs={before} />
        <Group title="Led to" docs={after} />
      </div>
    </section>
  )
}
