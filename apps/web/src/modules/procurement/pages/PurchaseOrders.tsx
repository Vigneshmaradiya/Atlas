import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { Link, useSearchParams } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { allPages } from '@/api/all-pages'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn, SortState } from '@/components/data-grid/types'
import { EmptyState, PageHeader, StatusBadge } from '@/components/page'
import { Button } from '@/components/ui/button'
import { SearchField } from '@/components/controls'
import { StatusTabs } from '@/components/status-tabs'
import type { components } from '@/api/schema'
import { GuidePanel } from '@/components/guide'
import { purchaseOrders as guide } from '@/help/lists'

type Order = components['schemas']['Summary']
const STATUSES = ['draft', 'approved', 'partially_received', 'received', 'cancelled']
const statusLabel = (s: string) => s.charAt(0).toUpperCase() + s.slice(1).replace('_', ' ')

// Columns are data: a tenant's custom fields (ADR 0009) will be appended here without touching the grid.
const COLUMNS: GridColumn<Order>[] = [
  { id: 'number', header: 'Number', kind: 'mono', sortable: true, value: (o) => o.number, render: (o) => <Link className="font-medium underline-offset-4 hover:underline" to={`/purchase-orders/${o.id}`}>{o.number}</Link> },
  { id: 'company', header: 'Company', sortable: true, value: (o) => o.company_name },
  { id: 'supplier', header: 'Supplier', sortable: true, value: (o) => o.supplier_name },
  { id: 'warehouse', header: 'Warehouse', value: (o) => o.warehouse_code, defaultHidden: true },
  { id: 'date', header: 'Date', kind: 'date', sortable: true, value: (o) => o.order_date },
  { id: 'status', header: 'Status', sortable: true, value: (o) => o.status, render: (o) => <StatusBadge status={o.status} /> },
  { id: 'total', header: 'Total (incl. tax)', kind: 'money', sortable: true, value: (o) => o.total, currency: (o) => o.currency },
  { id: 'base_total', header: 'In base currency', kind: 'money', value: (o) => o.base_total, currency: (o) => o.base_currency },
]

export default function PurchaseOrders() {
  const [q, setQ] = useState('')
  const [params] = useSearchParams()
  const [status, setStatus] = useState(params.get('status') ?? '') // lets Home link straight to a filtered list
  const [offset, setOffset] = useState(0)
  const [limit, setLimit] = useState(25)
  const [sort, setSort] = useState<SortState>(null)
  const orders = useQuery({
    queryKey: ['purchase-orders', q, status, offset, limit, sort],
    placeholderData: keepPreviousData,
    queryFn: () => ok(api.GET('/purchase-orders', {
      params: { query: { q: q || undefined, status: status || undefined, limit, offset, sort: sort?.id, dir: sort ? (sort.desc ? 'desc' : 'asc') : undefined } },
    })),
  })
  const EXPORT_MAX = 5000
  const exportAll = async () => {
    const rows = await allPages<Order>((o) => ok(api.GET('/purchase-orders', { params: { query: { q: q || undefined, status: status || undefined, limit: 200, offset: o, sort: sort?.id, dir: sort ? (sort.desc ? 'desc' : 'asc') : undefined } } })), EXPORT_MAX)
    return { rows, truncated: rows.length >= EXPORT_MAX && (orders.data?.total ?? 0) > EXPORT_MAX }
  }
  // Counts follow the search text but not the chosen status, so the tabs always show the whole picture.
  const counts = useQuery({
    queryKey: ['purchase-orders', 'counts', q],
    placeholderData: keepPreviousData,
    queryFn: () => ok(api.GET('/purchase-orders/counts', { params: { query: { q: q || undefined } } })),
  })
  const byStatus = new Map(counts.data?.map((c) => [c.status, c.count]))
  const tabs = [{ value: '', label: 'All', count: [...byStatus.values()].reduce((a, b) => a + b, 0) },
    ...STATUSES.map((s) => ({ value: s, label: statusLabel(s), count: byStatus.get(s) ?? 0 }))]
  const reset = <T,>(set: (v: T) => void) => (v: T) => { set(v); setOffset(0) }

  return (
    <div className="space-y-6">
      <PageHeader title="Purchase orders" description="Orders to suppliers, from draft to received."
        actions={<Button render={<Link to="/purchase-orders/new" />}>New purchase order</Button>} />
      <GuidePanel topic={guide} />
      <DataGrid cards
        caption="Purchase orders"
        exportAll={exportAll}
        columns={COLUMNS}
        rows={orders.data?.items}
        getRowId={(o) => o.id}
        loading={orders.isFetching}
        error={orders.error}
        onRetry={() => orders.refetch()}
        sort={sort}
        onSortChange={reset(setSort)}
        page={orders.data && { offset, limit, total: orders.data.total }}
        onPageChange={setOffset}
        onLimitChange={reset(setLimit)}
        empty={q || status ? <EmptyState title="No purchase orders match" hint="Try a different search or another status tab." />
          : <EmptyState title="No purchase orders yet" hint="A purchase order asks a supplier for goods. Add a supplier and a product first. Someone other than you approves the order, then you receive the goods." action={<Button variant="outline" render={<Link to="/purchase-orders/new" />}>Create the first purchase order</Button>} />}
        tabs={counts.data && <StatusTabs label="Order status" tabs={tabs} value={status} onChange={reset(setStatus)} />}
        toolbar={<>
          <SearchField label="Search purchase orders" placeholder="Search number or supplier" value={q} onSearch={reset(setQ)} />
        </>}
      />
    </div>
  )
}
