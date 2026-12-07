import { useQuery } from '@tanstack/react-query'
import { AlertTriangle, ArrowUpRight, ClipboardCheck, PackageCheck, Plus } from 'lucide-react'
import type { ReactNode } from 'react'
import { Link } from 'react-router'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { useAuth } from '@/auth-context'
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

const greeting = () => { const h = new Date().getHours(); return h < 12 ? 'Good morning' : h < 18 ? 'Good afternoon' : 'Good evening' }
const today = new Intl.DateTimeFormat('en-GB', { weekday: 'long', day: 'numeric', month: 'long' }).format(new Date())

/** Home: what needs attention across purchasing and inventory, from the user's own permissions. */
export default function Dashboard() {
  const { user } = useAuth()
  const { me, can } = useMe()
  const orders = can('purchase_order.read')
  const stock = can('stock.read')
  const count = (status: string) => useQuery({ // eslint-disable-line react-hooks/rules-of-hooks -- fixed call order
    queryKey: ['home', 'orders', status], enabled: orders,
    queryFn: async () => (await ok(api.GET('/purchase-orders', { params: { query: { status, limit: 1 } } }))).total,
  })
  const drafts = count('draft')
  const approver = can('purchase_order.approve')
  // Approvers count what they can decide now (the server applies the policy); everyone else sees all drafts.
  const inbox = useQuery({ queryKey: ['approvals-inbox', 'count'], enabled: approver,
    queryFn: async () => (await ok(api.GET('/approvals/inbox', { params: { query: { limit: 1 } } }))).total })
  const approved = count('approved')
  const partial = count('partially_received')
  const low = useQuery({ queryKey: ['stock', 'low'], enabled: stock, queryFn: () => ok(api.GET('/stock/low')) })
  // The to-do list: an approver's own inbox (what they can decide now, with the step), everyone else's all drafts.
  const waiting = useQuery({
    queryKey: ['home', 'waiting', approver], enabled: orders,
    queryFn: async () => approver
      ? (await ok(api.GET('/approvals/inbox', { params: { query: { limit: 6 } } }))).items.map((o) => ({ ...o, note: o.step_no ? `Step ${o.step_no}${o.step_role ? `, ${o.step_role}` : ''}` : 'Final sign-off' }))
      : (await ok(api.GET('/purchase-orders', { params: { query: { status: 'draft', limit: 6 } } }))).items.map((o) => ({ ...o, note: 'Draft' })),
  })
  const recent = readRecent(user?.profile.sub ?? '')
  const moves = useQuery({
    queryKey: ['home', 'moves'], enabled: stock,
    queryFn: () => ok(api.GET('/stock/movements', { params: { query: { limit: 6 } } })),
  })
  const first = user?.profile.given_name ?? user?.profile.preferred_username ?? ''
  const open = (approved.data ?? 0) + (partial.data ?? 0)
  const kpis = [
    orders && <Kpi key="a" to={approver ? '/approvals' : '/purchase-orders?status=draft'} icon={<ClipboardCheck className="size-4" aria-hidden />} label="Awaiting approval" value={approver ? inbox.data : drafts.data}
      note={approver ? 'orders waiting for your decision' : 'draft orders not yet approved'} attention />,
    orders && <Kpi key="b" to="/purchase-orders?status=approved" icon={<PackageCheck className="size-4" aria-hidden />} label="Ready to receive" value={approved.isPending || partial.isPending ? undefined : open}
      note="approved or partly received" />,
    stock && <Kpi key="c" to="/stock" icon={<AlertTriangle className="size-4" aria-hidden />} label="Below reorder level" value={low.data?.length}
      note="items at or under their level" attention />,
  ].filter(Boolean)

  return (
    <div className="space-y-6">
      <PageHeader title={`${greeting()}${first ? `, ${first}` : ''}`} description={`${today}${me ? ` at ${me.tenant_name}` : ''}. Here is what needs attention.`}
        actions={can('purchase_order.write') && <Button render={<Link to="/purchase-orders/new" />}><Plus className="size-4" aria-hidden />New purchase order</Button>} />

      {kpis.length > 0 && <div className={cn('grid divide-y overflow-hidden rounded-xl border bg-card sm:divide-x sm:divide-y-0', kpis.length === 3 ? 'sm:grid-cols-3' : kpis.length === 2 ? 'sm:grid-cols-2' : '')}>{kpis}</div>}

      <div className="grid gap-6 lg:grid-cols-5">
        {orders && (
          <div className="lg:col-span-3">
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
                    {(moves.data?.items ?? []).map((m) => (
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
