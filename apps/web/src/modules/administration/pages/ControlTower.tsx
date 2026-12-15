import { useQuery } from '@tanstack/react-query'
import { CheckCircle2, CircleAlert, ShieldAlert } from 'lucide-react'
import type { ReactNode } from 'react'
import { Link } from 'react-router'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import type { components } from '@/api/schema'
import { BarList, Donut, LineChart } from '@/components/charts'
import { KpiTile } from '@/components/kpi'
import { ErrorState, PageHeader } from '@/components/page'
import { Skeleton } from '@/components/ui/skeleton'
import { compactMoney, compactNumber, formatDateTime, formatMoney } from '@/lib/format'
import { Panel } from '@/screens/Dashboard'
import { useCompany } from '@/modules/finance/CompanyPicker'
import { FilterBar, FilterField } from '@/components/filter-bar'

type Kpi = components['schemas']['Kpi']
type Bucket = components['schemas']['AmountBucket']

/** Percent change as a trend. `inverse`: a rise is bad news. No previous figure to divide by: say so instead of inventing a percent. */
function trend(k: Kpi, inverse = false) {
  const [v, p] = [Number(k.value), Number(k.previous)]
  const direction = v === p ? 'flat' : v > p ? 'up' : 'down'
  const value = p === 0 ? (v === 0 ? 'No change' : 'New') : `${v > p ? '+' : '-'}${(Math.abs((v - p) / p) * 100).toFixed(1)}%`
  return { value, direction, inverse, note: 'vs previous 30 days' } as const
}

function Tile({ label, k, currency, to, inverse }: { label: string; k: Kpi; currency: string; to: string; inverse?: boolean }) {
  if (k.value == null) return (
    <KpiTile label={label} value="Not set" to="/finance-settings"><p className="text-sm text-muted-foreground">{k.hint}</p></KpiTile>
  )
  return <KpiTile label={label} value={compactMoney(k.value, currency)} to={to} trend={trend(k, inverse)}><p className="sr-only">{formatMoney(k.value, currency)}</p></KpiTile>
}

/** A section's data: skeleton while loading, the error with retry, else the children. */
function Load<T>({ q, children }: { q: { data?: T; error: Error | null; refetch: () => unknown }; children: (d: T) => ReactNode }) {
  if (q.error) return <div className="p-4"><ErrorState error={q.error} onRetry={() => q.refetch()} /></div>
  if (!q.data) return <div className="space-y-3 p-5" role="status" aria-label="Loading"><Skeleton className="h-4 w-1/3" /><Skeleton className="h-24 w-full" /></div>
  return <>{children(q.data)}</>
}

const Quiet = ({ title, hint, to, link }: { title: string; hint: string; to: string; link: string }) => (
  <div className="rounded-card border border-dashed border-input/60 px-4 py-5 text-center text-sm">
    <p className="font-medium">{title}</p>
    <p className="mt-1 text-muted-foreground">{hint} <Link className="underline underline-offset-4" to={to}>{link}</Link>.</p>
  </div>
)

function Aging({ title, buckets, currency, caption, to, quiet }: { title: string; buckets: Bucket[]; currency: string; caption: string; to: string; quiet: ReactNode }) {
  const total = buckets.reduce((s, b) => s + Number(b.amount), 0)
  return (
    <Panel title={title} to={to} link="Open aging">
      <div className="px-5 pb-5">
        {total === 0 ? quiet : <>
          <Donut caption={caption} total={total} data={buckets.map((b) => ({ label: b.label, value: Number(b.amount) }))} />
          <p className="mt-3 text-center text-xs text-muted-foreground">Open invoices in {currency}, by how late they are today.</p>
        </>}
      </div>
    </Panel>
  )
}

const ago = (iso: string) => {
  const m = Math.max(0, Math.round((Date.now() - Date.parse(iso)) / 60000))
  return m < 1 ? 'just now' : m < 60 ? `${m} min ago` : m < 1440 ? `${Math.round(m / 60)} h ago` : formatDateTime(iso)
}

/** The administrator's overview (ADR 0059): money, operations and control, each from its own summary. Read-only; every tile links to the screen that explains it. */
export default function ControlTower() {
  const { companyId, picker, companies } = useCompany()
  const enabled = !!companyId
  const money = useQuery({ queryKey: ['tower', 'money', companyId], enabled, staleTime: 60_000, queryFn: () => ok(api.GET('/control-tower/money', { params: { query: { company_id: companyId } } })) })
  const ops = useQuery({ queryKey: ['tower', 'operations', companyId], enabled, staleTime: 60_000, queryFn: () => ok(api.GET('/control-tower/operations', { params: { query: { company_id: companyId } } })) })
  const control = useQuery({ queryKey: ['tower', 'control'], staleTime: 60_000, queryFn: () => ok(api.GET('/control-tower/control')) })
  const company = companies.data?.find((c) => c.id === companyId)?.name
  const m = money.data
  const cur = m?.currency ?? 'INR'
  const compactCur = (n: number) => compactNumber(n)
  return (
    <div className="space-y-6">
      <PageHeader title="Control tower" description={`${company ? company + ': ' : ''}how the business is doing, from posted entries and open documents. Figures refresh every minute.`} />
      {picker && <FilterBar label="Control tower filters"><FilterField label="Company" width="w-64">{picker}</FilterField></FilterBar>}

      <section aria-label="Money" className="space-y-4">
        <h2 className="text-lg font-semibold tracking-tight">Money</h2>
        {money.error ? <ErrorState error={money.error} onRetry={() => money.refetch()} /> : !m ? (
          <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">{Array.from({ length: 6 }, (_, i) => <Skeleton key={i} className="h-36 rounded-card" />)}</div>
        ) : (
          <>
            <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
              <Tile label="Revenue, last 30 days" k={m.revenue} currency={cur} to="/profit-loss" />
              <Tile label="Expenses, last 30 days" k={m.expenses} currency={cur} to="/profit-loss" inverse />
              <Tile label="Net result, last 30 days" k={m.net_result} currency={cur} to="/profit-loss" />
              <Tile label="Cash and bank" k={m.cash} currency={cur} to="/balance-sheet" />
              <Tile label="Receivables" k={m.receivables} currency={cur} to="/receivables-aging" inverse />
              <Tile label="Payables" k={m.payables} currency={cur} to="/payables-aging" inverse />
            </div>
            <div className="grid gap-4 xl:grid-cols-2 xl:items-start">
              <div className="xl:col-span-2">
                <Panel title="Revenue and expenses, 12 months" to="/profit-loss" link="Profit and loss">
                  <div className="px-5 pb-5">
                    {m.months.every((p) => Number(p.revenue) === 0 && Number(p.expenses) === 0)
                      ? <Quiet title="No posted entries in the last 12 months" hint="Post journal entries to see the trend." to="/journal-entries" link="Journal entries" />
                      : <LineChart caption={`Revenue and expenses per month in ${cur}`} format={compactCur} xLabels={m.months.map((p) => new Date(`${p.month}-01T00:00:00Z`).toLocaleDateString('en-IN', { month: 'short', year: '2-digit', timeZone: 'UTC' }))}
                        series={[{ label: 'Revenue', tone: 'success', values: m.months.map((p) => Number(p.revenue)) }, { label: 'Expenses', tone: 'ink', values: m.months.map((p) => Number(p.expenses)) }]} />}
                  </div>
                </Panel>
              </div>
              <Aging title="Receivables aging" buckets={m.receivables_aging} currency={cur} caption="receivable" to="/receivables-aging" quiet={<Quiet title="Nothing outstanding" hint="Customer invoices that are posted and unpaid appear here." to="/customer-invoices" link="Customer invoices" />} />
              <Aging title="Payables aging" buckets={m.payables_aging} currency={cur} caption="payable" to="/payables-aging" quiet={<Quiet title="Nothing owed" hint="Supplier invoices that are posted and unpaid appear here." to="/supplier-invoices" link="Supplier invoices" />} />
              <Panel title="Top customers, last 12 months" to="/customer-statement" link="Statements">
                <div className="px-5 pb-5">{m.top_customers.length === 0 ? <Quiet title="No posted invoices yet" hint="Invoice a delivered order to rank customers." to="/customer-invoices" link="Customer invoices" /> : <BarList data={m.top_customers.map((r) => ({ label: r.name, value: Number(r.amount) }))} format={compactCur} />}</div>
              </Panel>
              <Panel title="Top suppliers, last 12 months" to="/supplier-invoices" link="Supplier invoices">
                <div className="px-5 pb-5">{m.top_suppliers.length === 0 ? <Quiet title="No posted supplier invoices yet" hint="Post a supplier invoice to rank suppliers." to="/supplier-invoices" link="Supplier invoices" /> : <BarList data={m.top_suppliers.map((r) => ({ label: r.name, value: Number(r.amount), tone: 'warning' }))} format={compactCur} />}</div>
              </Panel>
            </div>
          </>
        )}
      </section>

      <section aria-label="Operations" className="space-y-4">
        <h2 className="text-lg font-semibold tracking-tight">Operations</h2>
        <div className="grid gap-4 xl:grid-cols-3 xl:items-start">
          <Panel title="Open purchase orders" to="/purchase-orders" link="Orders">
            <Load q={ops}>{(o) => {
              const label: Record<string, string> = { draft: 'Draft', approved: 'Approved', partially_received: 'Partly received' }
              const total = o.purchase_orders.reduce((s, r) => s + r.count, 0)
              return <div className="px-5 pb-5">{total === 0 ? <Quiet title="No open orders" hint="Drafts, approved and part-received orders show here." to="/purchase-orders/new" link="New order" /> : <>
                <BarList data={o.purchase_orders.map((r) => ({ label: label[r.status] ?? r.status, value: r.count }))} />
                <p className="mt-3 text-xs text-muted-foreground">Value in {o.currency}: {o.purchase_orders.map((r) => `${label[r.status]} ${compactNumber(Number(r.value))}`).join(', ')}.</p></>}</div>
            }}</Load>
          </Panel>
          <Panel title="Waiting for approval" to="/approvals" link="My inbox">
            <Load q={ops}>{(o) => {
              const n = o.orders_awaiting_approval + o.requisitions_awaiting_approval
              return <div className="px-5 pb-5">{n === 0 ? <Quiet title="Nothing is waiting" hint="Draft orders and submitted requisitions that need a decision show here." to="/requisitions" link="Requisitions" /> : <>
                <p className="mb-3 text-sm"><span className="font-semibold tabular-nums">{o.orders_awaiting_approval}</span> orders and <span className="font-semibold tabular-nums">{o.requisitions_awaiting_approval}</span> requisitions; the oldest has waited <span className="font-semibold tabular-nums">{o.oldest_approval_days}</span> {o.oldest_approval_days === 1 ? 'day' : 'days'}.</p>
                <BarList data={o.approval_ages.map((b, i) => ({ label: b.label, value: b.count, tone: i === 3 ? 'destructive' : i === 2 ? 'warning' : 'primary' }))} /></>}</div>
            }}</Load>
          </Panel>
          <Panel title="Stock value by warehouse" to="/stock" link="Stock">
            <Load q={ops}>{(o) => (
              <div className="px-5 pb-5">{o.stock_by_warehouse.length === 0 || o.stock_by_warehouse.every((w) => Number(w.value) === 0) ? <Quiet title="No valued stock" hint="Receive goods or post opening stock to see its value." to="/stock" link="Stock" /> : <>
                <BarList data={o.stock_by_warehouse.map((w) => ({ label: w.name, value: Number(w.value), tone: 'success' }))} format={compactCur} />
                <p className="mt-3 text-xs text-muted-foreground">In {o.currency}, quantity times the latest known cost.{o.stock_by_warehouse.some((w) => w.uncosted > 0) && ' Some products have no known cost and are left out.'}</p></>}</div>
            )}</Load>
          </Panel>
        </div>
      </section>

      <section aria-label="Control" className="space-y-4">
        <h2 className="text-lg font-semibold tracking-tight">Control</h2>
        <div className="grid gap-4 xl:grid-cols-3 xl:items-start">
          <Panel title="Ledger integrity" to="/audit-chain" link="Open">
            <Load q={control}>{(c) => {
              const i = c.integrity
              const bad = i.failed > 0, fine = !bad && i.never_verified === 0 && i.chains > 0
              const Icon = bad ? ShieldAlert : fine ? CheckCircle2 : CircleAlert
              return (
                <div className="space-y-2 px-5 pb-5">
                  <p className={`flex items-center gap-2 text-lg font-semibold ${bad ? 'text-destructive' : fine ? 'text-success' : 'text-warning'}`}><Icon className="size-5 shrink-0" aria-hidden />{bad ? 'A check failed' : fine ? 'Verified' : 'Not verified yet'}</p>
                  <p className="text-sm text-muted-foreground">{i.verified_ok} of {i.chains} ledgers verified{i.failed > 0 && `, ${i.failed} failed`}{i.never_verified > 0 && `, ${i.never_verified} never checked`}.</p>
                  <p className="text-sm text-muted-foreground">{i.last_verified_at ? `Last check ${formatDateTime(i.last_verified_at)}.` : 'No check has been run. Open Ledger integrity and choose Verify now.'}</p>
                </div>
              )
            }}</Load>
          </Panel>
          <div className="xl:col-span-2">
            <Panel title="Recent activity" to="/audit-chain" link="Ledger integrity">
              <Load q={control}>{(c) => c.activity.length === 0 ? <div className="px-5 pb-5"><Quiet title="No activity yet" hint="Changes made by people appear here as they happen." to="/" link="Home" /></div> : (
                <ul className="divide-y divide-border/60 px-5 pb-2">
                  {c.activity.map((a, i) => (
                    <li key={i} className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-0.5 py-2.5 text-sm">
                      <span className="min-w-0 flex-1 basis-60 break-words">{a.link ? <Link className="underline-offset-4 hover:underline" to={a.link}>{a.text}</Link> : a.text}</span>
                      <time dateTime={a.at} className="shrink-0 text-xs text-muted-foreground">{ago(a.at)}</time>
                    </li>
                  ))}
                </ul>
              )}</Load>
            </Panel>
          </div>
        </div>
      </section>
    </div>
  )
}
