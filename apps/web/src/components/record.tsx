import { ChevronLeft } from 'lucide-react'
import type { ReactNode } from 'react'
import { Link } from 'react-router'
import { type FieldDef } from '@/components/custom-fields'
import { cn } from '@/lib/utils'

export type Fact = { label: string; value: ReactNode }

/**
 * The top of a record page: a way back, the record's name with its status, the actions that change it, and the few facts
 * people look for first. Every record page (supplier, product, and later orders) opens the same way.
 */
export function RecordHeader({ backTo, backLabel, title, meta, actions, facts }: {
  backTo: string
  backLabel: string
  title: ReactNode
  /** Beside the title: a code, a status badge. */
  meta?: ReactNode
  actions?: ReactNode
  facts?: Fact[]
}) {
  return (
    <header className="space-y-4 border-b pb-5">
      <Link to={backTo} className="inline-flex items-center gap-1 text-sm text-muted-foreground hover:text-foreground">
        <ChevronLeft className="size-4" aria-hidden />{backLabel}
      </Link>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex min-w-0 flex-wrap items-center gap-3">
          <h1 className="text-2xl leading-tight font-semibold tracking-tight text-balance">{title}</h1>
          {meta}
        </div>
        {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
      </div>
      {facts && facts.length > 0 && (
        <dl className="flex flex-wrap gap-x-10 gap-y-2 text-sm">
          {facts.map((f) => (
            <div key={f.label} className="min-w-0">
              <dt className="text-xs text-muted-foreground">{f.label}</dt>
              <dd className="font-medium">{f.value}</dd>
            </div>
          ))}
        </dl>
      )}
    </header>
  )
}

/** A titled block of a record page: label and value pairs, or anything else, on a bordered surface. */
export function RecordSection({ title, actions, children, className }: { title: string; actions?: ReactNode; children: ReactNode; className?: string }) {
  return (
    <section aria-label={title} className={cn('rounded-lg border bg-card', className)}>
      <div className="flex items-center justify-between gap-2 border-b px-5 py-3">
        <h2 className="text-sm font-semibold">{title}</h2>
        {actions}
      </div>
      <div className="p-5">{children}</div>
    </section>
  )
}

const dash = <span aria-hidden className="inline-block h-px w-3 bg-muted-foreground/60 align-middle" />

/** Label and value pairs in two columns. A missing value is a quiet dash. */
export function Details({ items }: { items: Fact[] }) {
  return (
    <dl className="grid gap-x-10 gap-y-4 text-sm sm:grid-cols-2">
      {items.map((i) => (
        <div key={i.label}>
          <dt className="text-xs text-muted-foreground">{i.label}</dt>
          <dd className="mt-0.5 break-words">{i.value || dash}</dd>
        </div>
      ))}
    </dl>
  )
}

/** The stored custom field values of a record. A switched-off field shows only while some value is still stored. */
export function CustomFieldDetails({ defs, extensions }: { defs: FieldDef[] | undefined; extensions: unknown }) {
  const stored = (extensions ?? {}) as Record<string, unknown>
  const shown = (defs ?? []).filter((d) => d.active || stored[d.key] !== undefined)
  if (!shown.length) return <p className="text-sm text-muted-foreground">No custom fields yet.</p>
  return (
    <Details items={shown.map((d) => {
      const v = stored[d.key]
      return { label: d.label, value: typeof v === 'boolean' ? (v ? 'Yes' : 'No') : (v as string | undefined) }
    })} />
  )
}
