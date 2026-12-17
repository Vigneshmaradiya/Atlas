import { useQuery } from '@tanstack/react-query'
import { useMemo, useState } from 'react'
import { Link } from 'react-router'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { EmptyState, PageHeader, StatusBadge } from '@/components/page'
import { StatusTabs } from '@/components/status-tabs'
import { formatDate, formatMoney } from '@/lib/format'

type Summary = components['schemas']['IncomingSummary']

/** Purchase orders that customers connected on Atlas sent to this organisation. */
export default function IncomingOrders() {
  const [tab, setTab] = useState('')
  const orders = useQuery({ queryKey: ['incoming-orders', tab], queryFn: () => ok(api.GET('/incoming-orders', { params: { query: { status: tab || undefined } } })) })
  const columns = useMemo<GridColumn<Summary>[]>(() => [
    { id: 'po', header: 'Customer order', kind: 'mono', value: (o) => o.buyer_po_number, render: (o) => <Link to={`/incoming-orders/${o.id}`} className="font-medium hover:underline">{o.buyer_po_number}</Link> },
    { id: 'customer', header: 'Customer', value: (o) => o.customer_name },
    { id: 'date', header: 'Wanted by', value: (o) => o.requested_date ?? '', render: (o) => (o.requested_date ? formatDate(o.requested_date) : 'Not set') },
    { id: 'total', header: 'Total', kind: 'money', value: (o) => o.total, currency: (o) => o.currency, render: (o) => formatMoney(o.total, o.currency) },
    { id: 'status', header: 'Status', value: (o) => o.status, render: (o) => <StatusBadge status={o.status === 'received' ? 'needs_answer' : o.status} /> },
    { id: 'progress', header: 'Progress', value: (o) => (o.invoiced_at ? 'Invoiced' : o.shipped_at ? 'Shipped' : ''), render: (o) => (o.invoiced_at ? 'Invoiced' : o.shipped_at ? 'Shipped' : '') },
    { id: 'received', header: 'Received', value: (o) => o.created_at, render: (o) => formatDate(o.created_at) },
  ], [])
  const tabs = [{ value: '', label: 'All' }, { value: 'received', label: 'To answer' }, { value: 'confirmed', label: 'Confirmed' }, { value: 'rejected', label: 'Rejected' }]
  return (
    <div className="space-y-6">
      <PageHeader title="Incoming orders" description="Purchase orders your customers sent you from their own Atlas. Confirm or reject each one; after confirming you can send a ship notice and an invoice." />
      <DataGrid cards caption="Incoming orders" columns={columns} rows={orders.data} getRowId={(o) => o.id} loading={orders.isFetching} error={orders.error} onRetry={() => orders.refetch()}
        tabs={<StatusTabs label="Order status" tabs={tabs} value={tab} onChange={setTab} />}
        empty={<EmptyState title="No incoming orders" hint="When a connected customer sends you a purchase order it appears here." />} />
    </div>
  )
}
