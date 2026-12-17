import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { Link } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { allPages } from '@/api/all-pages'
import type { components } from '@/api/schema'
import { SearchField } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { EmptyState, PageHeader, StatusBadge } from '@/components/page'
import { StatusTabs } from '@/components/status-tabs'
import { Button } from '@/components/ui/button'
import { useMe } from '@/shell/me'
import { GuidePanel } from '@/components/guide'
import { salesOrders as guide } from '@/help/lists'

type Row = components['schemas']['OrderHeader']
const STATUSES = ['draft', 'confirmed', 'partially_delivered', 'delivered', 'cancelled']
const label = (s: string) => s.charAt(0).toUpperCase() + s.slice(1).replace('_', ' ')

const COLUMNS: GridColumn<Row>[] = [
  { id: 'number', header: 'Number', kind: 'mono', value: (r) => r.number, render: (r) => <Link className="font-medium underline-offset-4 hover:underline" to={`/sales-orders/${r.id}`}>{r.number}</Link> },
  { id: 'customer', header: 'Customer', value: (r) => r.customer_name },
  { id: 'warehouse', header: 'Warehouse', value: (r) => r.warehouse_code, defaultHidden: true },
  { id: 'date', header: 'Date', kind: 'date', value: (r) => r.order_date },
  { id: 'status', header: 'Status', value: (r) => r.status, render: (r) => <StatusBadge status={r.status} /> },
  { id: 'total', header: 'Total', kind: 'money', value: (r) => r.total, currency: (r) => r.currency },
  { id: 'base_total', header: 'In base currency', kind: 'money', value: (r) => r.base_total, currency: (r) => r.base_currency },
]

export default function SalesOrders() {
  const { can } = useMe()
  const [q, setQ] = useState('')
  const [status, setStatus] = useState('')
  const [offset, setOffset] = useState(0)
  const [limit, setLimit] = useState(25)
  const query = (o: number, l: number) => ({ q: q || undefined, status: status || undefined, limit: l, offset: o })
  const list = useQuery({
    queryKey: ['sales-orders', q, status, offset, limit],
    placeholderData: keepPreviousData,
    queryFn: () => ok(api.GET('/sales-orders', { params: { query: query(offset, limit) } })),
  })
  const EXPORT_MAX = 5000
  const exportAll = async () => {
    const rows = await allPages<Row>((o) => ok(api.GET('/sales-orders', { params: { query: query(o, 200) } })), EXPORT_MAX)
    return { rows, truncated: rows.length >= EXPORT_MAX && (list.data?.total ?? 0) > EXPORT_MAX }
  }
  const reset = <T,>(set: (v: T) => void) => (v: T) => { set(v); setOffset(0) }
  const tabs = [{ value: '', label: 'All' }, ...STATUSES.map((s) => ({ value: s, label: label(s) }))]
  return (
    <div className="space-y-6">
      <PageHeader title="Sales orders" description="What customers have bought. Confirm an order to commit to it, then deliver it from stock, in part or in full."
        actions={can('sales_order.write') && <Button render={<Link to="/sales-orders/new" />}>New sales order</Button>} />
      <GuidePanel topic={guide} />
      <DataGrid cards caption="Sales orders" exportAll={exportAll} columns={COLUMNS} rows={list.data?.items} getRowId={(r) => r.id} loading={list.isFetching} error={list.error} onRetry={() => list.refetch()}
        page={list.data && { offset, limit, total: list.data.total }} onPageChange={setOffset} onLimitChange={reset(setLimit)}
        tabs={<StatusTabs label="Order status" tabs={tabs} value={status} onChange={reset(setStatus)} />}
        empty={<EmptyState title={q || status ? 'No orders match' : 'No sales orders yet'} hint={q || status ? 'Try a different search or tab.' : 'A sales order is what a customer has bought. Confirm it, then deliver it from stock. Create one directly, or from an accepted quotation.'} action={!q && !status && can('sales_order.write') ? <Button variant="outline" render={<Link to="/sales-orders/new" />}>Create the first sales order</Button> : undefined} />}
        toolbar={<SearchField label="Search sales orders" placeholder="Search number or customer" value={q} onSearch={reset(setQ)} />} />
    </div>
  )
}
