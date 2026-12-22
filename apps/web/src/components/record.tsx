import { isValidElement, useEffect, useRef, useState, type ReactNode } from 'react'
import { type FieldDef } from '@/components/custom-fields-lib'
import { cn } from '@/lib/utils'
import { useRecordTitle } from '@/shell/record-title'

/** The record's name from a title: a string, or the first text of a fragment such as `<>{o.number} <StatusBadge /></>`. */
function nameOf(title: ReactNode): string | undefined {
  if (typeof title === 'string') return title
  if (isValidElement<{ children?: ReactNode }>(title)) return [title.props.children].flat().find((c): c is string => typeof c === 'string' && c.trim() !== '')?.trim()
  return undefined
}

export type Fact = { label: string; value: ReactNode }

/**
 * The top of a record page: a way back, the record's name with its status, the actions that change it, and the few facts
 * people look for first. Every record page (supplier, product, and later orders) opens the same way.
 */
export function RecordHeader({ title, meta, actions, facts }: {
  title: ReactNode
  /** Beside the title: a code, a status badge. */
  meta?: ReactNode
  actions?: ReactNode
  facts?: Fact[]
}) {
  useRecordTitle(nameOf(title))
  return (
    <header className="space-y-4 border-b pb-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex min-w-0 flex-wrap items-center gap-3">
          <h1 className="font-display text-[1.75rem] leading-tight font-normal tracking-[-0.02em] text-balance sm:text-4xl">{title}</h1>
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

/**
 * The anchor bar of an object page (Fiori): links under the header that jump to a section of the same page and show which one
 * you are in. Sections stay on the page, so nothing is hidden and printing or searching still finds everything. Each target
 * needs the matching `id` and `scroll-mt-14` so the sticky bar does not cover its heading.
 */
export function AnchorBar({ items, title }: { items: { id: string; label: string }[]; /** Shown at the left once the page header has scrolled away, so you still know which record this is. */ title?: ReactNode }) {
  const [active, setActive] = useState(items[0]?.id)
  const [collapsed, setCollapsed] = useState(false)
  const clicked = useRef(0) // until when the scroll watcher stays quiet, so a click on a section of a short page keeps its highlight
  useEffect(() => {
    const h1 = document.querySelector('main h1')
    if (!h1) return
    const io = new IntersectionObserver(([e]) => setCollapsed(!e.isIntersecting && e.boundingClientRect.top < 0), { root: document.getElementById('main') })
    io.observe(h1)
    return () => io.disconnect()
  }, [])
  const key = items.map((i) => i.id).join(',') // the links, not the array: it is rebuilt on every render of the page
  useEffect(() => {
    const root = document.getElementById('main')
    const seen = new Map<string, boolean>()
    const io = new IntersectionObserver((entries) => {
      entries.forEach((e) => seen.set(e.target.id, e.isIntersecting))
      if (Date.now() < clicked.current) return
      const first = items.find((i) => seen.get(i.id))
      if (first) setActive(first.id)
    }, { root, rootMargin: '-56px 0px -55% 0px' }) // the band just under the sticky bar
    items.forEach((i) => { const el = document.getElementById(i.id); if (el) io.observe(el) })
    return () => io.disconnect()
  }, [key]) // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <nav aria-label="Sections" className="sticky top-0 z-10 -mx-4 flex gap-5 overflow-x-auto border-b bg-card px-4 sm:-mx-6 sm:px-6 lg:-mx-8 lg:px-8">
      {title && (
        <span aria-hidden className={cn('flex h-11 shrink-0 items-center gap-2 border-r pr-5 text-sm font-semibold transition-opacity', collapsed ? 'opacity-100' : 'hidden')}>{title}</span>
      )}
      {items.map((i) => (
        <a key={i.id} href={`#${i.id}`} aria-current={active === i.id ? 'location' : undefined}
          onClick={(e) => { e.preventDefault(); clicked.current = Date.now() + 1000; setActive(i.id); document.getElementById(i.id)?.scrollIntoView({ behavior: 'smooth', block: 'start' }) }}
          className={cn('-mb-px flex h-11 shrink-0 items-center border-b-2 border-transparent text-sm whitespace-nowrap text-muted-foreground hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring',
            active === i.id && 'border-primary font-semibold text-foreground')}>
          {i.label}
        </a>
      ))}
    </nav>
  )
}

/** A titled block of a record page: label and value pairs, or anything else, on a bordered surface. */
export function RecordSection({ id, title, actions, children, className }: { id?: string; title: string; actions?: ReactNode; children: ReactNode; className?: string }) {
  return (
    <section id={id} aria-label={title} className={cn('scroll-mt-14 rounded-card bg-card shadow-soft ring-1 ring-border/70 [contain:content] [content-visibility:auto] [contain-intrinsic-size:auto_12rem]', className)}>
      <div className="flex items-center justify-between gap-2 border-b px-(--panel-pad) py-3">
        <h2 className="text-sm font-semibold">{title}</h2>
        {actions}
      </div>
      <div className="p-(--panel-pad)">{children}</div>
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
