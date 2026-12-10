import { useQuery } from '@tanstack/react-query'
import { AlertTriangle, ArrowRight, ArrowUpRight, ClipboardCheck, PackageCheck, Plus } from 'lucide-react'
import type { ReactNode } from 'react'
import { Link } from 'react-router'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { useAuth } from '@/auth-context'
import { BarList, Donut, Sparkline, StackedBar, type Datum } from '@/components/charts'
import { EmptyState, ErrorState, PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { formatDateTime, formatMoney } from '@/lib/format'
import { readRecent } from '@/lib/recent'
import { cn } from '@/lib/utils'
import { useMe } from '@/shell/me'

/** One figure of the strip: a label, the number, and what it counts. The whole cell opens the list behind it. */
function Kpi({ to, icon, label, value, note, attention }: { to: string; icon: ReactNode; label: string; value?: number; note: string; attention?: boolean }) {
  return (
    <Link to={to} className="group flex flex-col gap-3 p-5 transition-colors hover:bg-accent/50">
      <span className="flex items-center justify-between text-sm font-medium">
        <span className="flex items-center gap-2 text-muted-foreground">{icon}{label}</span>
        <ArrowUpRight className="size-4 text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100" aria-hidden />
      </span>
      {value === undefined ? <Skeleton className="h-9 w-14" /> : <span className={cn('font-display text-4xl leading-none tabular-nums', attention && value > 0 && 'text-warning')}>{value}</span>}
      <span className="text-sm text-muted-foreground">{note}</span>
    </Link>
  )
}

/** A titled list on one surface: the header row carries the title and the link to the full list. */
function Panel({ title, to, link, children }: { title: string; to: string; link: string; children: ReactNode }) {
  return (
    <section aria-label={title} className="overflow-hidden rounded-xl border bg-card">
      <header className="flex min-h-12 items-center justify-between border-b px-4">
        <h2 className="text-sm font-semibold">{title}</h2>
        <Link to={to} className="text-sm text-muted-foreground hover:text-foreground">{link}</Link>
      </header>
      {children}
    </section>
  )
}

/** Shown to administrators until the setup checklist is complete: what is left, and where to do it. */
function SetupCard() {
  const status = useQuery({ queryKey: ['setup', 'status'], queryFn: () => ok(api.GET('/setup/status')), staleTime: 30_000 })
  if (!status.data || status.data.complete) return null
  const left = status.data.items.filter((i) => !i.done)
  const done = status.data.items.length - left.length
  return (
    <section aria-label="Setup checklist" className="flex flex-wrap items-center gap-4 rounded-xl border bg-card p-4">
      <div className="min-w-0 flex-1">
        <h2 className="text-sm font-semibold">Finish setting up Atlas ({done} of {status.data.items.length} done)</h2>
        <p className="text-sm text-muted-foreground">Next: {left[0].label}{left.length > 1 ? `, and ${left.length - 1} more` : ''}.</p>
      </div>
      <Button render={<Link to={status.data.needs_company ? '/setup' : left[0].href} />}>{status.data.needs_company ? 'Start setup' : 'Continue'}</Button>
      <Button variant="outline" render={<Link to="/setup" />}>See checklist</Button>
    </section>
  )
}

const greeting = () => { const h = new Date().getHours(); return h < 12 ? 'Good morning' : h < 18 ? 'Good afternoon' : 'Good evening' }
const today = new Intl.DateTimeFormat('en-GB', { weekday: 'long', day: 'numeric', month: 'long' }).format(new Date())

/** One step of the business flow: what it is, how many are open, and where it leads. */
function Step({ to, label, count }: { to: string; label: string; count?: number }) {
  return (
    <li className="flex items-center gap-2 [&:last-child>svg]:hidden">
      <Link to={to} className="flex min-w-28 flex-col rounded-lg border bg-background px-3 py-2 transition-colors hover:border-ring hover:bg-accent/50">
        <span className="text-xs text-muted-foreground">{label}</span>
        <span className="font-display text-2xl tabular-nums">{count === undefined ? '–' : count}</span>
      </Link>
      <ArrowRight className="size-4 shrink-0 text-muted-foreground" aria-hidden />
    </li>
  )
}

const num = (s: string) => Number(s) || 0
const dayKey = (iso: string) => iso.slice(0, 10)

/** Home: what needs attention, how things stand, and how the work flows between modules, from the user's own permissions. */
export default function Dashboard() {
  const { user } = useAuth()
  const { me, can } = useMe()
  const orders = can('purchase_order.read')
  const stock = can('stock.read')
  const reqs = can('requisition.read')
  const sales = can('sales_order.read')
  const quotes = can('quotation.read')
  const payables = can('supplier_invoice.read') || can('finance.read')
  const approver = can('purchase_order.approve')

  const total = (key: string, enabled: boolean, fn: () => Promise<{ total: number }>) =>
    useQuery({ queryKey: ['home', key], enabled, queryFn: async () => (await fn()).total, staleTime: 30_000 }) // eslint-disable-line react-hooks/rules-of-hooks -- fixed call order
  const po = (status: string) => total(`po-${status}`, orders, () => ok(api.GET('/purchase-orders', { params: { query: { status, limit: 1 } } })))
  const drafts = po('draft'), approved = po('approved'), partial = po('partially_received'), received = po('received'), cancelled = po('cancelled')
  const inbox = useQuery({ queryKey: ['approvals-inbox', 'count'], enabled: approver,
    queryFn: async () => (await ok(api.GET('/approvals/inbox', { params: { query: { limit: 1 } } }))).total })
  const reqOpen = total('req-submitted', reqs, () => ok(api.GET('/purchase-requisitions', { params: { query: { status: 'submitted', limit: 1 } } })))
  const soConfirmed = total('so-confirmed', sales, () => ok(api.GET('/sales-orders', { params: { query: { status: 'confirmed', limit: 1 } } })))
  const soPartial = total('so-partial', sales, () => ok(api.GET('/sales-orders', { params: { query: { status: 'partially_delivered', limit: 1 } } })))
  const quoteSent = total('quote-sent', quotes, () => ok(api.GET('/quotations', { params: { query: { status: 'sent', limit: 1 } } })))
  const invoicesDraft = total('inv-draft', payables, () => ok(api.GET('/supplier-invoices', { params: { query: { status: 'draft', limit: 1 } } })))
  const invoicesPosted = total('inv-posted', payables, () => ok(api.GET('/supplier-invoices', { params: { query: { status: 'posted', limit: 1 } } })))

  const low = useQuery({ queryKey: ['stock', 'low'], enabled: stock, queryFn: () => ok(api.GET('/stock/low')) })
  const overview = useQuery({ queryKey: ['home', 'overview'], enabled: stock, queryFn: () => ok(api.GET('/stock/overview')), staleTime: 30_000 })
  const moves = useQuery({ queryKey: ['home', 'moves'], enabled: stock, queryFn: () => ok(api.GET('/stock/movements', { params: { query: { limit: 200 } } })), staleTime: 30_000 })
  const companies = useQuery({ queryKey: ['companies'], enabled: can('finance.read'), queryFn: () => ok(api.GET('/companies')) })
  const companyId = companies.data?.[0]?.id ?? ''
  const aging = useQuery({ queryKey: ['home', 'aging', companyId], enabled: !!companyId && can('finance.read'),
    queryFn: () => ok(api.GET('/ap/aging', { params: { query: { company_id: companyId } } })), staleTime: 30_000 })
  const waiting = useQuery({
    queryKey: ['home', 'waiting', approver], enabled: orders,
    queryFn: async () => approver
      ? (await ok(api.GET('/approvals/inbox', { params: { query: { limit: 6 } } }))).items.map((o) => ({ ...o, note: o.step_no ? `Step ${o.step_no}${o.step_role ? `, ${o.step_role}` : ''}` : 'Final sign-off' }))
      : (await ok(api.GET('/purchase-orders', { params: { query: { status: 'draft', limit: 6 } } }))).items.map((o) => ({ ...o, note: 'Draft' })),
  })
  const recent = readRecent(user?.profile.sub ?? '')
  const first = user?.profile.given_name ?? user?.profile.preferred_username ?? ''
  const open = (approved.data ?? 0) + (partial.data ?? 0)

  const kpis = [
    orders && <Kpi key="a" to={approver ? '/approvals' : '/purchase-orders?status=draft'} icon={<ClipboardCheck className="size-4" aria-hidden />} label="Awaiting approval" value={approver ? inbox.data : drafts.data}
      note={approver ? 'orders waiting for your decision' : 'draft orders not yet approved'} attention />,
    orders && <Kpi key="b" to="/purchase-orders?status=approved" icon={<PackageCheck className="size-4" aria-hidden />} label="Ready to receive" value={approved.isPending || partial.isPending ? undefined : open}
      note="approved or partly received" />,
    stock && <Kpi key="c" to="/stock" icon={<AlertTriangle className="size-4" aria-hidden />} label="Below reorder level" value={low.data?.length}
      note="items at or under their level" attention />,
    sales && <Kpi key="d" to="/sales-orders" icon={<PackageCheck className="size-4" aria-hidden />} label="Sales orders to deliver" value={soConfirmed.isPending || soPartial.isPending ? undefined : (soConfirmed.data ?? 0) + (soPartial.data ?? 0)}
      note="confirmed or partly delivered" />,
  ].filter(Boolean)

  const orderStatus: Datum[] = [
    { label: 'Draft', value: drafts.data ?? 0, tone: 'muted', to: '/purchase-orders?status=draft' },
    { label: 'Approved', value: approved.data ?? 0, tone: 'primary' },
    { label: 'Partly received', value: partial.data ?? 0, tone: 'warning' },
    { label: 'Received', value: received.data ?? 0, tone: 'success' },
    { label: 'Cancelled', value: cancelled.data ?? 0, tone: 'destructive' },
  ]
  const orderTotal = orderStatus.reduce((s, d) => s + d.value, 0)

  const byWarehouse: Datum[] = (overview.data ?? []).map((w) => ({ label: w.warehouse_name, value: num(w.available), tone: num(w.available) < 0 ? 'destructive' : 'primary' }))
  const days = Array.from({ length: 14 }, (_, i) => { const d = new Date(); d.setDate(d.getDate() - (13 - i)); return d.toISOString().slice(0, 10) })
  const perDay = days.map((d) => (moves.data?.items ?? []).filter((m) => dayKey(m.created_at) === d).length)

  const cur = aging.data?.rows[0]?.currency
  const rows = (aging.data?.rows ?? []).filter((r) => r.currency === cur)
  const sum = (f: (r: (typeof rows)[number]) => string) => rows.reduce((s, r) => s + num(f(r)), 0)
  const agingData: Datum[] = [
    { label: 'Not yet due', value: sum((r) => r.current), tone: 'success' },
    { label: '1-30 days', value: sum((r) => r.days_1_30), tone: 'primary' },
    { label: '31-60 days', value: sum((r) => r.days_31_60), tone: 'warning' },
    { label: '61+ days', value: sum((r) => r.days_61_plus), tone: 'destructive' },
  ]

  const flow = [
    reqs && <Step key="1" to="/purchase-requisitions" label="Requisitions to approve" count={reqOpen.data} />,
    orders && <Step key="2" to="/purchase-orders" label="Orders to approve" count={(drafts.data ?? 0)} />,
    orders && <Step key="3" to="/purchase-orders?status=approved" label="Goods to receive" count={open} />,
    stock && <Step key="4" to="/stock" label="Below reorder" count={low.data?.length} />,
    payables && <Step key="5" to="/supplier-invoices" label="Invoices to post" count={invoicesDraft.data} />,
    payables && <Step key="6" to="/supplier-payments" label="Invoices to pay" count={invoicesPosted.data} />,
  ].filter(Boolean)
  const salesFlow = [
    quotes && <Step key="q" to="/quotations" label="Quotes sent" count={quoteSent.data} />,
    sales && <Step key="s" to="/sales-orders" label="Orders to deliver" count={(soConfirmed.data ?? 0) + (soPartial.data ?? 0)} />,
  ].filter(Boolean)

  return (
    <div className="space-y-6">
      <PageHeader title={`${greeting()}${first ? `, ${first}` : ''}`} description={`${today}${me ? ` at ${me.tenant_name}` : ''}${me?.roles?.length ? ` as ${me.roles.join(', ')}` : ''}. Here is what needs attention.`}
        actions={<>
          {can('requisition.write') && <Button variant="outline" render={<Link to="/purchase-requisitions/new" />}>New requisition</Button>}
          {can('purchase_order.write') && <Button render={<Link to="/purchase-orders/new" />}><Plus className="size-4" aria-hidden />New purchase order</Button>}
        </>} />

      {can('setup.run') && <SetupCard />}

      {kpis.length > 0 && <div className={cn('grid divide-y overflow-hidden rounded-xl border bg-card sm:divide-x sm:divide-y-0', kpis.length >= 4 ? 'sm:grid-cols-2 lg:grid-cols-4' : kpis.length === 3 ? 'sm:grid-cols-3' : kpis.length === 2 ? 'sm:grid-cols-2' : '')}>{kpis}</div>}

      {(flow.length > 0 || salesFlow.length > 0) && (
        <section aria-label="How work flows" className="space-y-3 rounded-xl border bg-card p-4">
          <h2 className="text-sm font-semibold">How work flows between modules</h2>
          {flow.length > 0 && <div className="space-y-1.5"><p className="text-xs text-muted-foreground">Buy to pay</p><ol className="flex flex-wrap items-center gap-2">{flow}</ol></div>}
          {salesFlow.length > 0 && <div className="space-y-1.5"><p className="text-xs text-muted-foreground">Quote to deliver</p><ol className="flex flex-wrap items-center gap-2">{salesFlow}</ol></div>}
        </section>
      )}

      <div className="grid gap-6 lg:grid-cols-2">
        {orders && (
          <Panel title="Purchase orders by status" to="/purchase-orders" link="All orders">
            <div className="p-4"><Donut data={orderStatus} total={orderTotal} caption="orders" /></div>
          </Panel>
        )}
        {stock && (
          <Panel title="Available stock by warehouse" to="/stock-overview" link="Warehouse overview">
            <div className="space-y-5 p-4">
              {byWarehouse.length === 0 ? <EmptyState title="No stock yet" hint="Receive goods against an approved order." className="border-0" /> : <BarList data={byWarehouse} />}
              {moves.data && <div><p className="mb-1 text-xs text-muted-foreground">Stock movements per day, last 14 days</p><Sparkline values={perDay} labels={[days[0].slice(5), days[13].slice(5)]} caption="Movements per day" /></div>}
            </div>
          </Panel>
        )}
        {can('finance.read') && (
          <Panel title={`Payables by age${cur ? ` (${cur})` : ''}`} to="/payables-aging" link="Open aging report">
            <div className="p-4">{aging.data && rows.length === 0 ? <p className="py-6 text-center text-sm text-muted-foreground">Nothing owed: posted supplier invoices with an open balance appear here.</p> : <StackedBar data={agingData} format={(n) => n.toLocaleString('en-GB', { maximumFractionDigits: 0 })} />}</div>
          </Panel>
        )}
      </div>

      <div className="grid gap-6 lg:grid-cols-5">
        {orders && (
          <div className={stock ? 'lg:col-span-3' : 'lg:col-span-5'}>
            <Panel title={approver ? 'Waiting for your decision' : 'Draft orders'} to={approver ? '/approvals' : '/purchase-orders?status=draft'} link="View all">
              {waiting.error ? <ErrorState error={waiting.error} onRetry={() => void waiting.refetch()} className="m-3" /> :
                waiting.data?.length === 0 ? <EmptyState title="Nothing is waiting" hint="Drafts appear here until someone other than their creator approves them." className="m-3 border-0" /> : (
                  <ul className="divide-y">
                    {(waiting.data ?? []).map((o) => (
                      <li key={o.id}>
                        <Link to={`/purchase-orders/${o.id}`} className="flex items-center gap-3 px-4 py-2.5 text-sm hover:bg-accent/50">
                          <span className="w-24 shrink-0 font-medium tabular-nums">{o.number}</span>
                          <span className="min-w-0 flex-1 truncate text-muted-foreground">{o.supplier_name}</span>
                          <span className="tabular-nums">{formatMoney(o.total, o.currency)}</span>
                          <span className="hidden w-32 shrink-0 text-right text-xs text-muted-foreground sm:block">{o.note}</span>
                        </Link>
                      </li>
                    ))}
                    {waiting.isPending && <li className="p-4"><Skeleton className="h-5 w-full" /></li>}
                  </ul>
                )}
            </Panel>
          </div>
        )}
        {stock && (
          <div className={orders ? 'lg:col-span-2' : 'lg:col-span-5'}>
            <Panel title="Latest stock movements" to="/stock" link="Open ledger">
              {moves.error ? <ErrorState error={moves.error} onRetry={() => void moves.refetch()} className="m-3" /> :
                moves.data?.items.length === 0 ? <EmptyState title="No movements yet" hint="Receiving goods against an approved order creates the first one." className="m-3 border-0" /> : (
                  <ul className="divide-y">
                    {(moves.data?.items ?? []).slice(0, 6).map((m) => (
                      <li key={m.id} className="flex items-center gap-3 px-4 py-2.5 text-sm">
                        <span className="min-w-0 flex-1"><span className="block truncate">{m.sku} at {m.warehouse_code}</span><span className="block text-xs text-muted-foreground">{formatDateTime(m.created_at)}</span></span>
                        <span className={cn('tabular-nums font-medium', Number(m.quantity) < 0 ? 'text-destructive' : 'text-success')}>{Number(m.quantity) > 0 ? '+' : ''}{m.quantity} {m.unit_code}</span>
                      </li>
                    ))}
                    {moves.isPending && <li className="p-4"><Skeleton className="h-5 w-full" /></li>}
                  </ul>
                )}
            </Panel>
          </div>
        )}
      </div>

      {recent.length > 0 && (
        <Panel title="Recently opened" to="/purchase-orders" link="All orders">
          <ul className="divide-y">
            {recent.map((r) => (
              <li key={r.to}>
                <Link to={r.to} className="flex items-center gap-3 px-4 py-2.5 text-sm hover:bg-accent/50">
                  <span className="w-20 shrink-0 text-xs text-muted-foreground">{r.kind}</span>
                  <span className="min-w-0 flex-1 truncate font-medium">{r.label}</span>
                </Link>
              </li>
            ))}
          </ul>
        </Panel>
      )}
    </div>
  )
}
