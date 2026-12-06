import { useQuery } from '@tanstack/react-query'
import { AlertTriangle, ArrowUpRight, ClipboardCheck, PackageCheck } from 'lucide-react'
import type { ReactNode } from 'react'
import { Link } from 'react-router'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { useAuth } from '@/auth'
import { EmptyState, ErrorState, PageHeader, Section, StatusBadge } from '@/components/page'
import { Skeleton } from '@/components/ui/skeleton'
import { formatDateTime, formatMoney } from '@/lib/format'
import { cn } from '@/lib/utils'
import { useMe } from '@/shell/me'

function Tile({ to, icon, label, value, note, tone }: { to: string; icon: ReactNode; label: string; value?: number; note: string; tone?: 'attention' }) {
  return (
    <Link to={to} className={cn('group flex flex-col justify-between gap-6 rounded-xl border bg-card p-5 transition-[color,background-color,border-color,box-shadow,opacity,transform] hover:-translate-y-0.5 hover:shadow-md', tone === 'attention' && value ? 'border-brass/60' : '')}>
      <div className="flex items-center justify-between text-muted-foreground">
        <span className="flex items-center gap-2 text-sm font-medium text-foreground">{icon}{label}</span>
        <ArrowUpRight className="size-4 opacity-0 transition-opacity group-hover:opacity-100" aria-hidden />
      </div>
      <div>
        {value === undefined ? <Skeleton className="h-10 w-16" /> : <div className="font-display text-5xl leading-none tabular-nums">{value}</div>}
        <div className="mt-2 text-sm text-muted-foreground">{note}</div>
      </div>
    </Link>
  )
}

const greeting = () => { const h = new Date().getHours(); return h < 12 ? 'Good morning' : h < 18 ? 'Good afternoon' : 'Good evening' }

/** Home: what needs attention across purchasing and inventory, from the user's own permissions. */
export default function Dashboard() {
  const { user } = useAuth()
  const { can } = useMe()
  const orders = can('purchase_order.read')
  const stock = can('stock.read')
  const count = (status: string) => useQuery({ // eslint-disable-line react-hooks/rules-of-hooks -- fixed call order
    queryKey: ['home', 'orders', status], enabled: orders,
    queryFn: async () => (await ok(api.GET('/purchase-orders', { params: { query: { status, limit: 1 } } }))).total,
  })
  const drafts = count('draft')
  const approved = count('approved')
  const partial = count('partially_received')
  const low = useQuery({ queryKey: ['stock', 'low'], enabled: stock, queryFn: () => ok(api.GET('/stock/low')) })
  const waiting = useQuery({
    queryKey: ['home', 'waiting'], enabled: orders,
    queryFn: () => ok(api.GET('/purchase-orders', { params: { query: { status: 'draft', limit: 5 } } })),
  })
  const moves = useQuery({
    queryKey: ['home', 'moves'], enabled: stock,
    queryFn: () => ok(api.GET('/stock/movements', { params: { query: { limit: 6 } } })),
  })
  const first = user?.profile.given_name ?? user?.profile.preferred_username ?? ''
  const open = (approved.data ?? 0) + (partial.data ?? 0)

  return (
    <div className="space-y-8">
      <PageHeader title={`${greeting()}${first ? `, ${first}` : ''}`} description="Here is what needs attention today." />

      <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
        {orders && <Tile to="/purchase-orders?status=draft" icon={<ClipboardCheck className="size-4" aria-hidden />} label="Awaiting approval" value={drafts.data}
          note={can('purchase_order.approve') ? 'draft orders to review and approve' : 'draft orders not yet approved'} tone="attention" />}
        {orders && <Tile to="/purchase-orders?status=approved" icon={<PackageCheck className="size-4" aria-hidden />} label="Ready to receive" value={approved.isPending || partial.isPending ? undefined : open}
          note="approved or partly received" />}
        {stock && <Tile to="/stock" icon={<AlertTriangle className="size-4" aria-hidden />} label="Below reorder level" value={low.data?.length}
          note="items at or under their level" tone="attention" />}
      </div>

      <div className="grid gap-8 lg:grid-cols-2">
        {orders && (
          <Section title="Waiting for approval" actions={<Link to="/purchase-orders?status=draft" className="text-sm text-muted-foreground hover:text-foreground">View all</Link>}>
            {waiting.error ? <ErrorState error={waiting.error} onRetry={() => void waiting.refetch()} /> :
              waiting.data?.items.length === 0 ? <EmptyState title="Nothing is waiting" hint="Drafts appear here until someone other than their creator approves them." /> : (
                <ul className="divide-y rounded-xl border bg-card">
                  {(waiting.data?.items ?? []).map((o) => (
                    <li key={o.id}>
                      <Link to={`/purchase-orders/${o.id}`} className="flex items-center gap-3 px-4 py-3 text-sm hover:bg-accent/60">
                        <span className="font-medium tabular-nums">{o.number}</span>
                        <span className="flex-1 truncate text-muted-foreground">{o.supplier_name}</span>
                        <span className="tabular-nums">{formatMoney(o.total, o.currency)}</span>
                        <StatusBadge status={o.status} />
                      </Link>
                    </li>
                  ))}
                  {waiting.isPending && <li className="p-4"><Skeleton className="h-5 w-full" /></li>}
                </ul>
              )}
          </Section>
        )}
        {stock && (
          <Section title="Latest stock movements" actions={<Link to="/stock" className="text-sm text-muted-foreground hover:text-foreground">Open ledger</Link>}>
            {moves.error ? <ErrorState error={moves.error} onRetry={() => void moves.refetch()} /> :
              moves.data?.items.length === 0 ? <EmptyState title="No movements yet" hint="Receiving goods against an approved order creates the first one." /> : (
                <ul className="divide-y rounded-xl border bg-card">
                  {(moves.data?.items ?? []).map((m) => (
                    <li key={m.id} className="flex items-center gap-3 px-4 py-3 text-sm">
                      <span className="w-32 shrink-0 whitespace-nowrap text-muted-foreground">{formatDateTime(m.created_at)}</span>
                      <span className="flex-1 truncate">{m.sku} at {m.warehouse_code}</span>
                      <span className={cn('tabular-nums font-medium', Number(m.quantity) < 0 ? 'text-destructive' : 'text-success')}>{Number(m.quantity) > 0 ? '+' : ''}{m.quantity} {m.unit_code}</span>
                    </li>
                  ))}
                  {moves.isPending && <li className="p-4"><Skeleton className="h-5 w-full" /></li>}
                </ul>
              )}
          </Section>
        )}
      </div>
    </div>
  )
}
