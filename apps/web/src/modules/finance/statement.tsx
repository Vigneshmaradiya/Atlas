import { ChevronDown, ChevronRight } from 'lucide-react'
import { Fragment, useMemo, useState, type ReactNode } from 'react'
import { Link } from 'react-router'
import type { components } from '@/api/schema'
import { EmptyState } from '@/components/page'
import { cn } from '@/lib/utils'
import { minorUnits } from '@/lib/format'

export type StatementAccount = components['schemas']['StatementAccount']
type Figure = components['schemas']['Figure']

/** "1,234.50" with the currency's own decimals; a negative is written in parentheses, never with a minus sign. */
export function plain(v: string | null | undefined, currency: string): string {
  if (v === null || v === undefined) return ''
  const n = Number(v)
  if (!Number.isFinite(n)) return v
  const d = minorUnits(currency)
  const s = new Intl.NumberFormat('en-IN', { minimumFractionDigits: d, maximumFractionDigits: d }).format(Math.abs(n))
  return n < 0 && Number(s.replace(/,/g, '')) !== 0 ? `(${s})` : s
}

/** Tabular figures, the decimals a shade lighter. */
export function Num({ value, currency, bold }: { value: string | null | undefined; currency: string; bold?: boolean }) {
  const s = plain(value, currency)
  const close = s.endsWith(')') ? ')' : ''
  const body = close ? s.slice(0, -1) : s
  const i = body.lastIndexOf('.')
  return (
    <span className={cn('tabular-nums', bold && 'font-semibold')}>
      {i < 0 ? body : <>{body.slice(0, i)}<span className="text-muted-foreground/70">{body.slice(i)}</span></>}{close}
    </span>
  )
}

// Group subtotals are added in whole units of 1/10000 (the ledger's precision) so no floating-point dust shows up as a phantom row.
const units = (v: string): bigint => {
  const m = /^(-?)(\d+)(?:\.(\d*))?$/.exec(v)
  if (!m) return 0n
  const n = BigInt(m[2]) * 10000n + BigInt((m[3] ?? '').padEnd(4, '0').slice(0, 4))
  return m[1] ? -n : n
}
const text = (n: bigint) => `${n < 0n ? '-' : ''}${(n < 0n ? -n : n) / 10000n}.${String((n < 0n ? -n : n) % 10000n).padStart(4, '0')}`

type Node = StatementAccount & { children: Node[]; amount: bigint; compare: bigint | null }

/** Nests accounts under their header parent and adds each header's subtotal. A node with no movement in either column is dropped. */
function tree(list: StatementAccount[], type: string, hasCompare: boolean): Node[] {
  const mine = list.filter((a) => a.account_type === type)
  const byId = new Map(mine.map((a) => [a.account_id, { ...a, children: [] as Node[], amount: 0n, compare: null } as Node]))
  const roots: Node[] = []
  for (const n of byId.values()) (n.parent_id && byId.get(n.parent_id) ? byId.get(n.parent_id)!.children : roots).push(n)
  const live = (n: Node) => n.amount !== 0n || (n.compare ?? 0n) !== 0n
  const sum = (n: Node): Node => {
    n.children = n.children.map(sum).filter(live)
    n.amount = units(n.figure.amount) + n.children.reduce((s, c) => s + c.amount, 0n)
    n.compare = hasCompare ? units(n.figure.compare ?? '0') + n.children.reduce((s, c) => s + (c.compare ?? 0n), 0n) : null
    return n
  }
  return roots.map(sum).filter(live)
}

export type Section = { type: string; title: string; total: Figure; /** An extra line under the accounts (the balance sheet's result). */ extra?: { label: string; figure: Figure }[] }

/**
 * An indented account-group tree with a subtotal per group and a total per section. Leaf accounts link to their lines (`drill`).
 * `hasCompare` adds the comparison column and the change. The sums of a group are only for display: the totals come from the server.
 */
export function StatementTable({ accounts, sections, currency, hasCompare, columns, drill, footer, empty }: {
  accounts: StatementAccount[]
  sections: Section[]
  currency: string
  hasCompare: boolean
  columns: [string, string]
  drill: (a: StatementAccount) => string
  footer?: ReactNode
  empty: boolean
}) {
  const [closed, setClosed] = useState<Set<string>>(new Set())
  const trees = useMemo(() => sections.map((s) => tree(accounts, s.type, hasCompare)), [accounts, sections, hasCompare])
  if (empty) return <EmptyState title="No posted entries in this period" hint="Only posted entries count; drafts do not." action={<Link className="underline underline-offset-4" to="/journal-entries">Journal entries</Link>} />
  const toggle = (id: string) => setClosed((c) => { const n = new Set(c); if (!n.delete(id)) n.add(id); return n })
  const change = (a: string, b: string | null | undefined) => (b === null || b === undefined ? null : text(units(a) - units(b)))
  const cells = (amount: string, compare: string | null | undefined, bold?: boolean) => (
    <>
      <td className="px-3 py-2 text-right whitespace-nowrap"><Num value={amount} currency={currency} bold={bold} /></td>
      {hasCompare && <td className="px-3 py-2 text-right whitespace-nowrap"><Num value={compare} currency={currency} bold={bold} /></td>}
      {hasCompare && <td className="px-3 py-2 text-right whitespace-nowrap text-muted-foreground"><Num value={change(amount, compare)} currency={currency} /></td>}
    </>
  )
  const rows = (nodes: Node[], depth: number): ReactNode =>
    nodes.map((n) => {
      const group = n.children.length > 0 || !n.postable
      const open = !closed.has(n.account_id)
      return (
        <Fragment key={n.account_id}>
          <tr className={cn('border-t border-border/60', group && 'bg-muted/40 font-semibold')}>
            <th scope="row" className="px-3 py-2 text-left font-[inherit]" style={{ paddingLeft: `${0.75 + depth * 1.25}rem` }}>
              {group ? (
                <button type="button" aria-expanded={open} aria-label={`${open ? 'Collapse' : 'Expand'} ${n.name}`} onClick={() => toggle(n.account_id)} className="inline-flex items-center gap-1 rounded-md outline-none focus-visible:outline-2 focus-visible:outline-ring">
                  {open ? <ChevronDown className="size-4" aria-hidden /> : <ChevronRight className="size-4" aria-hidden />}
                  <span className="font-mono text-xs text-muted-foreground">{n.code}</span> {n.name}
                </button>
              ) : (
                <Link to={drill(n)} className="underline-offset-4 hover:underline"><span className="font-mono text-xs text-muted-foreground">{n.code}</span> {n.name}</Link>
              )}
            </th>
            {cells(text(n.amount), n.compare === null ? null : text(n.compare), group)}
          </tr>
          {group && open && rows(n.children, depth + 1)}
        </Fragment>
      )
    })
  return (
    <div className="overflow-x-auto rounded-card bg-card shadow-soft ring-1 ring-border/70">
      <table className="w-full min-w-[18rem] text-sm">
        <caption className="sr-only">Statement in {currency}. Negative amounts are in parentheses.</caption>
        <thead>
          <tr className="sticky top-0 bg-card text-left text-xs text-muted-foreground">
            <th scope="col" className="px-3 py-2.5 font-medium">Account</th>
            <th scope="col" className="px-3 py-2.5 text-right font-medium">{columns[0]}</th>
            {hasCompare && <th scope="col" className="px-3 py-2.5 text-right font-medium">{columns[1]}</th>}
            {hasCompare && <th scope="col" className="px-3 py-2.5 text-right font-medium">Change</th>}
          </tr>
        </thead>
        <tbody>
          {sections.map((s, i) => (
            <Fragment key={s.type}>
              <tr className="border-t-2 border-border"><th scope="colgroup" colSpan={hasCompare ? 4 : 2} className="px-3 pt-4 pb-1 text-left text-xs font-semibold tracking-wide text-muted-foreground uppercase">{s.title}</th></tr>
              {rows(trees[i], 0)}
              {s.extra?.map((x) => <tr key={x.label} className="border-t border-border/60"><th scope="row" className="px-3 py-2 text-left font-normal" style={{ paddingLeft: '0.75rem' }}>{x.label}</th>{cells(x.figure.amount, x.figure.compare)}</tr>)}
              <tr className="border-t border-border bg-muted/60"><th scope="row" className="px-3 py-2 text-left font-semibold">Total {s.title.toLowerCase()}</th>{cells(s.total.amount, s.total.compare, true)}</tr>
            </Fragment>
          ))}
          {footer}
        </tbody>
      </table>
    </div>
  )
}

/** Dates as ISO strings, shifted without time zones. */
export const shift = (iso: string, days = 0, months = 0, years = 0) => {
  const d = new Date(`${iso}T00:00:00Z`)
  if (months || years) d.setUTCFullYear(d.getUTCFullYear() + years, d.getUTCMonth() + months, d.getUTCDate())
  d.setUTCDate(d.getUTCDate() + days)
  return d.toISOString().slice(0, 10)
}
const dayCount = (a: string, b: string) => Math.round((Date.parse(b) - Date.parse(a)) / 86_400_000) + 1

/** The comparison range for a "compare" choice: the same length just before, or the same dates a year earlier. */
export function compareRange(kind: string, from: string, to: string): [string, string] | null {
  if (kind === 'previous') return [shift(from, -dayCount(from, to)), shift(from, -1)]
  if (kind === 'year') return [shift(from, 0, 0, -1), shift(to, 0, 0, -1)]
  return null
}

export const longDate = (iso: string) => new Date(`${iso}T00:00:00Z`).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' })
