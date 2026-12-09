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
import { EmptyState, PageHeader } from '@/components/page'

type Row = components['schemas']['DeliveryHeader']

const deliveryColumns: GridColumn<Row>[] = [
  { id: 'number', header: 'Number', kind: 'mono', value: (r) => r.number, render: (r) => <Link className="font-medium underline-offset-4 hover:underline" to={`/deliveries/${r.id}`}>{r.number}</Link> },
  { id: 'order', header: 'Sales order', kind: 'mono', value: (r) => r.order_number, render: (r) => <Link className="underline-offset-4 hover:underline" to={`/sales-orders/${r.sales_order_id}`}>{r.order_number}</Link> },
  { id: 'customer', header: 'Customer', value: (r) => r.customer_name },
  { id: 'warehouse', header: 'Warehouse', value: (r) => r.warehouse_code },
  { id: 'date', header: 'Delivered', kind: 'date', value: (r) => r.delivered_at },
  { id: 'state', header: 'State', value: (r) => (r.reversal_reason ? 'Reversed' : 'Posted') },
]

/** Goods issued against sales orders. Posted deliveries are never edited; a reversal puts the stock back. */
export default function Deliveries() {
  const [q, setQ] = useState('')
  const [offset, setOffset] = useState(0)
  const [limit, setLimit] = useState(25)
  const list = useQuery({
    queryKey: ['deliveries', q, offset, limit],
    placeholderData: keepPreviousData,
    queryFn: () => ok(api.GET('/deliveries', { params: { query: { q: q || undefined, limit, offset } } })),
  })
  const EXPORT_MAX = 5000
  const exportAll = async () => {
    const rows = await allPages<Row>((o) => ok(api.GET('/deliveries', { params: { query: { q: q || undefined, limit: 200, offset: o } } })), EXPORT_MAX)
    return { rows, truncated: rows.length >= EXPORT_MAX && (list.data?.total ?? 0) > EXPORT_MAX }
  }
  const reset = <T,>(set: (v: T) => void) => (v: T) => { set(v); setOffset(0) }
  return (
    <div className="space-y-6">
      <PageHeader title="Deliveries" description="Goods issued against sales orders. Deliver from a confirmed sales order; reverse a delivery here if it was a mistake." />
      <DataGrid caption="Deliveries" exportAll={exportAll} columns={deliveryColumns} rows={list.data?.items} getRowId={(r) => r.id} loading={list.isFetching} error={list.error} onRetry={() => list.refetch()}
        page={list.data && { offset, limit, total: list.data.total }} onPageChange={setOffset} onLimitChange={reset(setLimit)}
        empty={<EmptyState title={q ? 'No deliveries match' : 'No deliveries yet'} hint={q ? 'Try a different search.' : 'Confirm a sales order, then deliver it.'} />}
        toolbar={<SearchField label="Search deliveries" placeholder="Search delivery, order or customer" value={q} onSearch={reset(setQ)} />} />
    </div>
  )
}
