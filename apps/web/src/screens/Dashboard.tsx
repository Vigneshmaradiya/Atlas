import { useQuery } from '@tanstack/react-query'
import { AlertTriangle, ArrowRight, BellRing, CheckCheck, ClipboardCheck, PackageCheck, PackageX, Receipt } from 'lucide-react'
import type { ReactNode } from 'react'
import { Link } from 'react-router'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { useAuth } from '@/auth-context'
import { BarList, Donut, LineChart, StackedBar, type Datum } from '@/components/charts'
import { KpiTile } from '@/components/kpi'
import { EmptyState, ErrorState, PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { compactMoney, formatDateTime, formatMoney } from '@/lib/format'
import { dedupeNotifications, useMarkRead } from '@/lib/notifications'
import { useSummary, type Summary } from '@/lib/home-summary'
import { QUICK_ACTIONS } from '@/lib/quick-actions'
import { readRecent } from '@/lib/recent'
import { cn } from '@/lib/utils'
import SpaceHome from '@/screens/SpaceHome'
import { NotificationRow } from '@/screens/Notifications'
import { AskComposer } from '@/shell/AskComposer'
import { trend } from '@/lib/trend'
import { HomeDashboard } from '@/modules/reports/HomeDashboard'
import { PinnedReports } from '@/modules/reports/PinnedReports'
import type { SpaceId } from '@/modules/types'
import { PendingInvitation } from '@/components/partner'
import { useMe } from '@/shell/me'
import { useSpace } from '@/shell/space'
import { spaceById } from '@/shell/spaces'
import { visibleNav } from '@/shell/nav'
import { useReducedMotion } from 'motion/react'
import { AnimatedCircularProgressBar } from '@/components/magicui/animated-circular-progress-bar'
import { AnimatedList } from '@/components/magicui/animated-list'

/** One figure of the strip: a label, the number, and what it counts. The whole cell opens the list behind it. */
export function Kpi({ to, label, value, note, attention, hero }: { to: string; icon?: ReactNode; label: string; value?: number | null; note: string; attention?: boolean; /** The one gradient tile of the page. */ hero?: boolean }) {
  if (value == null) return <div className="rounded-card bg-card p-6 shadow-soft ring-1 ring-border/70" role="status" aria-label={`Loading ${label}`}><Skeleton className="h-4 w-24" /><Skeleton className="mt-4 h-11 w-20" /></div>
  const warm = hero && attention && value > 0
  return (
    <KpiTile to={to} label={label} value={String(value)} tone={warm ? 'yellow' : 'white'}>
      <p className={cn('text-sm', warm ? 'text-(--tile-ink)' : 'text-muted-foreground')}>{note}</p>
    </KpiTile>
  )
}

/** A titled list on one surface: the header row carries the title and the link to the full list. */
export function Panel({ title, to, link, children }: { title: string; to: string; link: string; children: ReactNode }) {
  return (
    <section aria-label={title} className="overflow-hidden rounded-card bg-card shadow-soft ring-1 ring-border/70">
      <header className="flex min-h-16 items-center justify-between px-5">
        <h2 className="text-base font-semibold tracking-tight">{title}</h2>
        <Link to={to} className="shrink-0 rounded-pill bg-muted px-3 py-1 text-xs font-semibold whitespace-nowrap text-foreground transition-colors hover:bg-accent">{link}</Link>
      </header>
      {children}
    </section>
  )
}

/** Shown to administrators until the setup checklist is complete: what is left, and where to do it. */
export function SetupCard() {
  const status = useQuery({ queryKey: ['setup', 'status'], queryFn: () => ok(api.GET('/setup/status')), staleTime: 30_000 })
  if (!status.data || status.data.complete) return null
  const left = status.data.items.filter((i) => !i.done)
  const done = status.data.items.length - left.length
  return (
    <section aria-label="Setup checklist" className="flex flex-wrap items-center gap-4 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
      <AnimatedCircularProgressBar value={Math.round((done / status.data.items.length) * 100)} gaugePrimaryColor="var(--primary)" gaugeSecondaryColor="var(--muted)" aria-label={`${done} of ${status.data.items.length} setup steps done`} className="size-16 text-sm" />
      <div className="min-w-0 flex-1">
        <h2 className="text-base font-semibold tracking-tight">Finish setting up Atlas ({done} of {status.data.items.length} done)</h2>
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
function Step({ to, label, count }: { to: string; label: string; count?: number | null }) {
  return (
    <li className="flex items-center gap-2 [&:last-child>svg]:hidden">
      <Link to={to} className="flex min-w-32 flex-col rounded-card bg-muted/60 px-4 py-2.5 transition-[transform,box-shadow,background-color] duration-150 hover:-translate-y-0.5 hover:bg-card hover:shadow-soft">
        <span className="text-xs text-muted-foreground">{label}</span>
        <span className="font-display text-2xl tabular-nums">{count == null ? '–' : count}</span>
      </Link>
      <ArrowRight className="size-4 shrink-0 text-muted-foreground" aria-hidden />
    </li>
  )
}

/** What each menu section is for, in one line, for the Apps launchpad. A section not listed shows its first pages instead. */
const APP_BLURB: Record<string, string> = {
  Purchasing: 'Requisitions, purchase orders, approvals and receiving.',
  Sales: 'Quotations, sales orders and deliveries.',
  Inventory: 'Stock, transfers, counts, reservations and reports.',
  Finance: 'Journals, supplier invoices, payments and reports.',
  Controlling: 'Cost centres, budgets and variance.',
  Manufacturing: 'Bills of materials, production orders and shortages.',
  'Master data': 'Suppliers, customers, products and units.',
  Administration: 'Users, roles, modules, imports and settings.',
}

/** The spaces the user works in, as tiles. A person in several spaces starts here and picks one; one space opens straight into it. */
function SpaceTiles() {
  const { access, setActive } = useSpace()
  if (access.spaces.length < 2) return null
  return (
    <section aria-label="Spaces" className="space-y-2">
      <h2 className="text-base font-semibold tracking-tight">Your spaces</h2>
      <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
        {access.spaces.map((id) => {
          const sp = spaceById(id)
          if (!sp) return null
          return (
            <li key={id}>
              <button type="button" onClick={() => setActive(id)} className="flex h-full w-full items-start gap-3 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4 text-left transition-[transform,box-shadow] duration-150 hover:-translate-y-0.5 hover:shadow-float">
                <span className="grid size-9 shrink-0 place-items-center rounded-full bg-muted text-foreground"><sp.icon className="size-[1.125rem]" aria-hidden /></span>
                <span className="min-w-0"><span className="block text-sm font-semibold">{sp.label}</span><span className="block text-xs text-muted-foreground">{sp.blurb}</span></span>
              </button>
            </li>
          )
        })}
      </ul>
    </section>
  )
}

/** The modules the user can open, as tiles. Shown from three modules up; fewer are already one glance in the sidebar. */
function Apps() {
  const { can } = useMe()
  const apps = visibleNav(can).filter((g) => g.label !== 'Overview')
  if (apps.length < 3) return null
  return (
    <section aria-label="Apps" className="space-y-2">
      <h2 className="text-base font-semibold tracking-tight">Apps</h2>
      <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
        {apps.map((g) => {
          const Icon = g.items[0].icon
          return (
            <li key={g.label}>
              <Link to={g.items[0].to} className="flex h-full items-start gap-3 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4 transition-[transform,box-shadow] duration-150 hover:-translate-y-0.5 hover:shadow-float">
                <span className="grid size-9 shrink-0 place-items-center rounded-full bg-muted text-foreground"><Icon className="size-[1.125rem]" aria-hidden /></span>
                <span className="min-w-0">
                  <span className="block text-sm font-semibold">{g.label}</span>
                  <span className="block text-xs text-muted-foreground">{APP_BLURB[g.label] ?? g.items.slice(0, 3).map((i) => i.label).join(', ')}</span>
                </span>
              </Link>
            </li>
          )
        })}
      </ul>
    </section>
  )
}

/** Quick create: one button per document the user may start. */
export function QuickCreate({ space }: { space?: SpaceId }) {
  const { can } = useMe()
  const actions = QUICK_ACTIONS.filter((a) => can(a.permission) && (!space || a.space === space))
  if (actions.length === 0) return null
  return (
    <section aria-label="Quick create" className="space-y-2">
      <h2 className="text-base font-semibold tracking-tight">Quick create</h2>
      <div className="flex flex-wrap gap-2">
        {actions.map((a, i) => <Button key={a.to} variant={i === 0 ? 'default' : 'outline'} render={<Link to={a.to} />}><a.icon className="size-4" aria-hidden />{a.label}</Button>)}
      </div>
    </section>
  )
}


/** My work: what is waiting for this person, most urgent first, then their latest unread notifications. */
export function MyWork({ s, space }: { s?: Summary; space?: SpaceId }) {
  const { can } = useMe()
  const { one, all } = useMarkRead()
  const still = useReducedMotion()
  const unread = useQuery({ queryKey: ['notifications', 'home'], staleTime: 30_000,
    queryFn: () => ok(api.GET('/notifications', { params: { query: { unread: true, limit: 5 } } })) })
  const queue = s ? ([
    ['buying', s.approvals_waiting, '/approvals', ClipboardCheck, 'purchase orders waiting for your decision'],
    ['buying', can('requisition.approve') ? s.requisitions_submitted : null, '/requisitions?status=submitted', ClipboardCheck, 'requisitions to approve'],
    ['production', s.production_shortages, '/production-shortages', PackageX, 'production components in short supply'],
    ['warehouse', s.low_stock, '/stock', AlertTriangle, 'items at or below their reorder level'],
    ['accounting', s.invoices_overdue, '/supplier-invoices', Receipt, 'supplier invoices past their due date'],
  ] as const).filter(([sp, n]) => (n ?? 0) > 0 && (!space || sp === space)) : []
  return (
    <section aria-label="My work" className="overflow-hidden rounded-card bg-card shadow-soft ring-1 ring-border/70">
      <header className="flex min-h-16 items-center justify-between border-b px-5">
        <h2 className="text-base font-semibold tracking-tight">My work</h2>
        <Button variant="ghost" size="sm" disabled={!unread.data?.unread || all.isPending} onClick={() => all.mutate()}><CheckCheck className="size-4" aria-hidden />Mark read</Button>
      </header>
      {!s || unread.isPending ? <div className="space-y-3 p-4"><Skeleton className="h-5 w-full" /><Skeleton className="h-5 w-3/4" /></div> : (
        <div className="max-h-[26rem] overflow-y-auto">
          {queue.length > 0 && (
            <ul className="divide-y border-b">
              {queue.map(([, n, to, Icon, text]) => (
                <li key={to}>
                  <Link to={to} className="flex items-center gap-3 px-5 py-3 text-sm transition-colors hover:bg-muted/60">
                    <Icon className="size-4 shrink-0 text-warning" aria-hidden />
                    <span className="min-w-0 flex-1"><span className="font-semibold tabular-nums">{n}</span> {text}</span>
                    <ArrowRight className="size-4 text-muted-foreground" aria-hidden />
                  </Link>
                </li>
              ))}
            </ul>
          )}
          {unread.data && unread.data.items.length > 0 && (
            <ul className="divide-y">
              {still ? dedupeNotifications(unread.data.items).map((n) => <li key={n.id}><NotificationRow n={n} onOpen={() => one.mutate(n.id)} /></li>)
                : <AnimatedList delay={150}>{dedupeNotifications(unread.data.items).reverse().map((n) => <li key={n.id} className="list-none"><NotificationRow n={n} onOpen={() => one.mutate(n.id)} /></li>)}</AnimatedList>}
            </ul>
          )}
          {queue.length === 0 && (unread.data?.items.length ?? 0) === 0 && (
            <EmptyState icon={<BellRing className="size-5" aria-hidden />} title="You are all caught up" hint="Approvals, shortages, overdue invoices and news about your documents show up here." className="m-3 border-0" />
          )}
          {(unread.data?.total ?? 0) > 5 && <div className="border-t px-4 py-2 text-sm"><Link to="/notifications" className="text-muted-foreground hover:text-foreground">All {unread.data?.total} unread notifications</Link></div>}
        </div>
      )}
    </section>
  )
}

const num = (s: string) => Number(s) || 0
const dayKey = (iso: string) => iso.slice(0, 10)

/** Purchase orders by status, as one donut. Shared by Home and the Buying space. */
export function OrdersPanel({ s }: { s?: Summary }) {
  const orderStatus: Datum[] = [
    { label: 'Draft', value: s?.po_draft ?? 0, tone: 'muted', to: '/purchase-orders?status=draft' },
    { label: 'Approved', value: s?.po_approved ?? 0, tone: 'primary' },
    { label: 'Partly received', value: s?.po_partially_received ?? 0, tone: 'warning' },
    { label: 'Received', value: s?.po_received ?? 0, tone: 'success' },
    { label: 'Cancelled', value: s?.po_cancelled ?? 0, tone: 'destructive' },
  ]
  return (
    <Panel title="Purchase orders by status" to="/purchase-orders" link="All orders">
      <div className="p-4"><Donut data={orderStatus} total={orderStatus.reduce((t, d) => t + d.value, 0)} caption="orders" /></div>
    </Panel>
  )
}

/** Available stock per warehouse and the last fortnight of movements. Shared by Home and the Warehouse space. */
export function StockPanel() {
  const overview = useQuery({ queryKey: ['home', 'overview'], queryFn: () => ok(api.GET('/stock/overview')), staleTime: 30_000 })
  const moves = useQuery({ queryKey: ['home', 'moves'], queryFn: () => ok(api.GET('/stock/movements', { params: { query: { limit: 200 } } })), staleTime: 30_000 })
  const byWarehouse: Datum[] = (overview.data ?? []).map((w) => ({ label: w.warehouse_name, value: num(w.available), tone: num(w.available) < 0 ? 'destructive' : 'primary' }))
  const days = Array.from({ length: 14 }, (_, i) => { const d = new Date(); d.setDate(d.getDate() - (13 - i)); return d.toISOString().slice(0, 10) })
  const perDay = days.map((d) => (moves.data?.items ?? []).filter((m) => dayKey(m.created_at) === d).length)
  return (
    <Panel title="Available stock by warehouse" to="/stock-overview" link="Warehouse overview">
      <div className="space-y-5 p-4">
        {byWarehouse.length === 0 ? <EmptyState title="No stock yet" hint="Receive goods against an approved order." className="border-0" /> : <BarList data={byWarehouse} />}
        {moves.data && <div><p className="mb-2 text-xs font-medium text-muted-foreground">Stock movements per day, last 14 days</p><LineChart series={[{ label: 'Movements per day', values: perDay, tone: 'primary' }]} xLabels={days.map((d) => d.slice(5))} caption="Movements per day, last 14 days" /></div>}
      </div>
    </Panel>
  )
}

/** What the company owes suppliers, by age. Shared by Home and the Accounting space. */
export function PayablesPanel() {
  const companies = useQuery({ queryKey: ['companies'], queryFn: () => ok(api.GET('/companies')), staleTime: 60_000 })
  const companyId = companies.data?.[0]?.id ?? ''
  const aging = useQuery({ queryKey: ['home', 'aging', companyId], enabled: !!companyId,
    queryFn: () => ok(api.GET('/ap/aging', { params: { query: { company_id: companyId } } })), staleTime: 30_000 })
  const cur = aging.data?.rows[0]?.currency
  const rows = (aging.data?.rows ?? []).filter((r) => r.currency === cur)
  const sum = (f: (r: (typeof rows)[number]) => string) => rows.reduce((t, r) => t + num(f(r)), 0)
  const agingData: Datum[] = [
    { label: 'Not yet due', value: sum((r) => r.current), tone: 'success' },
    { label: '1-30 days', value: sum((r) => r.days_1_30), tone: 'primary' },
    { label: '31-60 days', value: sum((r) => r.days_31_60), tone: 'warning' },
    { label: '61+ days', value: sum((r) => r.days_61_plus), tone: 'destructive' },
  ]
  return (
    <Panel title={`Payables by age${cur ? ` (${cur})` : ''}`} to="/payables-aging" link="Open aging report">
      <div className="p-4">{aging.data && rows.length === 0 ? <p className="py-6 text-center text-sm text-muted-foreground">Nothing owed: posted supplier invoices with an open balance appear here.</p> : <StackedBar mode="ordered" data={agingData} format={(n) => n.toLocaleString('en-GB', { maximumFractionDigits: 0 })} />}</div>
    </Panel>
  )
}

/**
 * Home, composed from the user's own permissions: what is waiting for them, how to start work, how things stand, and how work
 * flows between modules. Every figure comes from one summary call; the rest are charts and lists, each cached for 30 seconds.
 */
function Overview() {
  const { user } = useAuth()
  const { me, can } = useMe()
  const orders = can('purchase_order.read')
  const stock = can('stock.read')
  const reqs = can('requisition.read')
  const sales = can('sales_order.read')
  const quotes = can('quotation.read')
  const payables = can('supplier_invoice.read') || can('finance.read')
  const approver = can('purchase_order.approve')

  const summary = useSummary()
  const s = summary.data
  const moves = useQuery({ queryKey: ['home', 'moves'], enabled: stock, queryFn: () => ok(api.GET('/stock/movements', { params: { query: { limit: 200 } } })), staleTime: 30_000 })
  const waiting = useQuery({
    queryKey: ['home', 'waiting', approver], enabled: orders, staleTime: 30_000,
    queryFn: async () => approver
      ? (await ok(api.GET('/approvals/inbox', { params: { query: { limit: 6 } } }))).items.map((o) => ({ ...o, note: o.step_no ? `Step ${o.step_no}${o.step_role ? `, ${o.step_role}` : ''}` : 'Final sign-off' }))
      : (await ok(api.GET('/purchase-orders', { params: { query: { status: 'draft', limit: 6 } } }))).items.map((o) => ({ ...o, note: 'Draft' })),
  })
  // Revenue and net result with their change on the previous 30 days: the control tower's own figures, for people who may read them.
  const money = can('audit.read') && can('finance.read')
  const companies = useQuery({ queryKey: ['companies'], enabled: money, queryFn: () => ok(api.GET('/companies')), staleTime: 60_000 })
  const companyId = companies.data?.[0]?.id ?? ''
  const tower = useQuery({ queryKey: ['tower', 'money', companyId], enabled: money && !!companyId, staleTime: 60_000, queryFn: () => ok(api.GET('/control-tower/money', { params: { query: { company_id: companyId } } })) })
  const recent = readRecent(user?.profile.sub ?? '')
  const first = user?.profile.given_name ?? user?.profile.preferred_username ?? ''
  const ready = s ? (s.po_approved ?? 0) + (s.po_partially_received ?? 0) : undefined
  const toDeliver = s ? (s.sales_orders_confirmed ?? 0) + (s.sales_orders_partially_delivered ?? 0) : undefined

  const t = tower.data
  const moneyTile = (key: string, label: string, k: NonNullable<typeof t>['revenue']) => k.value == null ? null
    : <KpiTile key={key} to="/profit-loss" label={label} value={compactMoney(k.value, t!.currency)} trend={trend(k)}>{(companies.data?.length ?? 0) > 1 && <p className="text-xs text-muted-foreground">{companies.data?.[0]?.name}</p>}<p className="sr-only">{k.value} {t!.currency}</p></KpiTile>
  const moneyTiles = t ? [moneyTile('rev', 'Revenue, last 30 days', t.revenue), moneyTile('net', 'Net result, last 30 days', t.net_result)].filter(Boolean) : []
  const counts = [
    orders && <Kpi key="a" to={approver ? '/approvals' : '/purchase-orders?status=draft'} label="Awaiting approval" value={s && (approver ? s.approvals_waiting : s.po_draft)}
      note={approver ? 'orders waiting for your decision' : 'draft orders not yet approved'} attention hero={moneyTiles.length === 0} />,
    orders && <Kpi key="b" to="/purchase-orders?status=approved" icon={<PackageCheck className="size-4" aria-hidden />} label="Ready to receive" value={ready}
      note="approved or partly received" />,
    stock && <Kpi key="c" to="/stock" icon={<AlertTriangle className="size-4" aria-hidden />} label="Below reorder level" value={s?.low_stock}
      note="items at or under their level" attention />,
    sales && <Kpi key="d" to="/sales-orders" icon={<PackageCheck className="size-4" aria-hidden />} label="Sales orders to deliver" value={toDeliver}
      note="confirmed or partly delivered" />,
  ].filter(Boolean)
  // Four tiles at most: with money figures they take two places, and the two counts that matter most keep theirs (the flow strip shows the rest).
  const kpis = moneyTiles.length > 0 ? [...moneyTiles, counts[0], ...counts.filter((c) => c && (c as { key: string }).key === 'c')].filter(Boolean).slice(0, 4) : counts

  const flow = [
    reqs && <Step key="1" to="/requisitions" label="Requisitions to approve" count={s?.requisitions_submitted} />,
    orders && <Step key="2" to="/purchase-orders" label="Orders to approve" count={s?.po_draft} />,
    orders && <Step key="3" to="/purchase-orders?status=approved" label="Goods to receive" count={ready} />,
    stock && <Step key="4" to="/stock" label="Below reorder" count={s?.low_stock} />,
    payables && <Step key="5" to="/supplier-invoices" label="Invoices to post" count={s?.invoices_draft} />,
    payables && <Step key="6" to="/supplier-payments" label="Invoices to pay" count={s?.invoices_posted} />,
  ].filter(Boolean)
  const salesFlow = [
    quotes && <Step key="q" to="/quotations" label="Quotes sent" count={s?.quotations_sent} />,
    sales && <Step key="s" to="/sales-orders" label="Orders to deliver" count={toDeliver} />,
  ].filter(Boolean)

  return (
    <div className="space-y-6">
      <PageHeader title={`${greeting()}${first ? `, ${first}` : ''}`} description={`${today}${me ? ` at ${me.tenant_name}` : ''}${me?.roles?.length ? ` as ${me.roles.join(', ')}` : ''}. Here is what needs attention.`} />

      <AskComposer />

      {can('setup.run') && <SetupCard />}

      {summary.error ? <ErrorState error={summary.error} onRetry={() => void summary.refetch()} /> :
        kpis.length > 0 && <div className={cn('grid gap-4', kpis.length >= 4 ? 'sm:grid-cols-2 xl:grid-cols-4' : kpis.length === 3 ? 'sm:grid-cols-3' : kpis.length === 2 ? 'sm:grid-cols-2' : '')}>{kpis}</div>}

      <QuickCreate />

      <div className="grid grid-cols-1 items-start gap-6 xl:grid-cols-3">
        <MyWork s={s} />
        <div className="grid gap-6 sm:grid-cols-2 xl:col-span-2">
          {orders && <OrdersPanel s={s} />}
          {stock && <StockPanel />}
        </div>
      </div>

      {(flow.length > 0 || salesFlow.length > 0) && (
        <section aria-label="How work flows" className="space-y-3 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
          <h2 className="text-base font-semibold tracking-tight">How work flows between modules</h2>
          {flow.length > 0 && <div className="space-y-1.5"><p className="text-xs text-muted-foreground">Buy to pay</p><ol className="flex flex-wrap items-center gap-2">{flow}</ol></div>}
          {salesFlow.length > 0 && <div className="space-y-1.5"><p className="text-xs text-muted-foreground">Quote to deliver</p><ol className="flex flex-wrap items-center gap-2">{salesFlow}</ol></div>}
        </section>
      )}

      <HomeDashboard />
      <PinnedReports />

      <SpaceTiles />
      <Apps />

      {can('finance.read') && <PayablesPanel />}

      <div className="grid grid-cols-1 gap-6 lg:grid-cols-5">
        {orders && (
          <div className={stock ? 'lg:col-span-3' : 'lg:col-span-5'}>
            <Panel title={approver ? 'Waiting for your decision' : 'Draft orders'} to={approver ? '/approvals' : '/purchase-orders?status=draft'} link="View all">
              {waiting.error ? <ErrorState error={waiting.error} onRetry={() => void waiting.refetch()} className="m-3" /> :
                waiting.data?.length === 0 ? <EmptyState title="Nothing is waiting" hint="Drafts appear here until someone other than their creator approves them." className="m-3 border-0" /> : (
                  <ul className="divide-y">
                    {(waiting.data ?? []).map((o) => (
                      <li key={o.id}>
                        <Link to={`/purchase-orders/${o.id}`} className="flex items-center gap-3 px-5 py-3 text-sm transition-colors hover:bg-muted/60">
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
                <Link to={r.to} className="flex items-center gap-3 px-5 py-3 text-sm transition-colors hover:bg-muted/60">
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

/** Home: the Overview, or the landing page of the space the person works in. */
export default function Dashboard() {
  const { active } = useSpace()
  return <><PendingInvitation />{active === 'all' ? <Overview /> : <SpaceHome space={active} />}</>
}
