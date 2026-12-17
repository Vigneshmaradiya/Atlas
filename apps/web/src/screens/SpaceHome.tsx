import { AlertTriangle, ClipboardCheck, PackageCheck, PackageX, Receipt, FileSignature, ScrollText } from 'lucide-react'
import type { ReactNode } from 'react'
import { Link } from 'react-router'
import { ErrorState, PageHeader } from '@/components/page'
import { useSummary } from '@/lib/home-summary'
import { Kpi, MyWork, OrdersPanel, PayablesPanel, QuickCreate, SetupCard, StockPanel } from '@/screens/Dashboard'
import { PinnedReports } from '@/modules/reports/PinnedReports'
import type { SpaceId } from '@/modules/types'
import { useMe } from '@/shell/me'
import { useSpace } from '@/shell/space'
import { sectionsOf, spaceById } from '@/shell/spaces'

/** The landing page of one space: only its figures, its share of My work, its quick-create buttons and its apps. */
export default function SpaceHome({ space }: { space: SpaceId }) {
  const { can } = useMe()
  const { access } = useSpace()
  const sp = spaceById(space)
  const summary = useSummary()
  const s = summary.data
  const approver = can('purchase_order.approve')
  const kpis: Record<SpaceId, ReactNode[]> = {
    buying: [
      can('purchase_order.read') && <Kpi key="a" to={approver ? '/approvals' : '/purchase-orders?status=draft'} icon={<ClipboardCheck className="size-4" aria-hidden />} label="Awaiting approval"
        value={s && (approver ? s.approvals_waiting : s.po_draft)} note={approver ? 'orders waiting for your decision' : 'draft orders not yet approved'} attention />,
      can('purchase_order.read') && <Kpi key="b" to="/purchase-orders?status=approved" icon={<PackageCheck className="size-4" aria-hidden />} label="Ready to receive"
        value={s ? (s.po_approved ?? 0) + (s.po_partially_received ?? 0) : undefined} note="approved or partly received" />,
    ],
    selling: [
      can('quotation.read') && <Kpi key="q" to="/quotations" icon={<FileSignature className="size-4" aria-hidden />} label="Quotes sent" value={s?.quotations_sent} note="waiting for the customer" />,
      can('sales_order.read') && <Kpi key="s" to="/sales-orders" icon={<PackageCheck className="size-4" aria-hidden />} label="Sales orders to deliver"
        value={s ? (s.sales_orders_confirmed ?? 0) + (s.sales_orders_partially_delivered ?? 0) : undefined} note="confirmed or partly delivered" />,
    ],
    warehouse: [
      can('stock.read') && <Kpi key="l" to="/stock" icon={<AlertTriangle className="size-4" aria-hidden />} label="Below reorder level" value={s?.low_stock} note="items at or under their level" attention />,
    ],
    accounting: [
      can('finance.read') && <Kpi key="d" to="/supplier-invoices" icon={<ScrollText className="size-4" aria-hidden />} label="Invoices to post" value={s?.invoices_draft} note="supplier invoices still in draft" />,
      can('finance.read') && <Kpi key="p" to="/supplier-payments" icon={<Receipt className="size-4" aria-hidden />} label="Invoices to pay" value={s?.invoices_posted} note="posted and not yet paid" />,
      can('finance.read') && <Kpi key="o" to="/supplier-invoices" icon={<Receipt className="size-4" aria-hidden />} label="Overdue" value={s?.invoices_overdue} note="past their due date" attention />,
    ],
    production: [
      can('production_order.read') && <Kpi key="sh" to="/production-shortages" icon={<PackageX className="size-4" aria-hidden />} label="Component shortages" value={s?.production_shortages} note="components in short supply" attention />,
    ],
    controlling: [],
    reports: [],
    administration: [],
  }
  const figures = kpis[space].filter(Boolean)
  const sections = sectionsOf(space, access.apps)

  return (
    <div className="space-y-6">
      <PageHeader title={sp?.label ?? 'Space'} description={sp?.blurb} />
      {space === 'administration' && can('setup.run') && <SetupCard />}

      <div className="grid grid-cols-1 items-start gap-6 lg:grid-cols-3">
        <MyWork s={s} space={space} />
        <div className="space-y-6 lg:col-span-2">
          <QuickCreate space={space} />
          {summary.error ? <ErrorState error={summary.error} onRetry={() => void summary.refetch()} /> :
            figures.length > 0 && <div className="grid divide-y overflow-hidden rounded-card bg-card shadow-soft ring-1 ring-border/70 sm:grid-cols-[repeat(auto-fit,minmax(11rem,1fr))] sm:divide-x sm:divide-y-0">{figures}</div>}
        </div>
      </div>

      {space === 'buying' && can('purchase_order.read') && <OrdersPanel s={s} />}
      {space === 'warehouse' && can('stock.read') && <StockPanel />}
      {space === 'accounting' && can('finance.read') && <PayablesPanel />}
      {space === 'reports' && <PinnedReports />}

      <section aria-label="Apps" className="space-y-3">
        <h2 className="text-base font-semibold tracking-tight">Apps in {sp?.label}</h2>
        <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
          {sections.map((g) => (
            <div key={g.label} className="rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
              <h3 className="mb-2 text-xs font-medium text-muted-foreground">{g.label}</h3>
              <ul className="space-y-0.5">
                {g.items.map(({ to, label, icon: Icon }) => (
                  <li key={to}><Link to={to} className="flex items-center gap-2.5 rounded-md px-2 py-1.5 text-sm hover:bg-accent/50"><Icon className="size-4 text-muted-foreground" aria-hidden />{label}</Link></li>
                ))}
              </ul>
            </div>
          ))}
        </div>
      </section>
    </div>
  )
}
