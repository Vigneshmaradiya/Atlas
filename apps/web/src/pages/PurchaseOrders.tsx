import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { Search } from 'lucide-react'
import { useState } from 'react'
import { Link, useSearchParams } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn, SortState } from '@/components/data-grid/types'
import { EmptyState, PageHeader, StatusBadge } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import type { components } from '@/api/schema'

type Order = components['schemas']['Summary']
const STATUSES = ['draft', 'approved', 'partially_received', 'received', 'cancelled']

// Columns are data: a tenant's custom fields (ADR 0014) will be appended here without touching the grid.
const COLUMNS: GridColumn<Order>[] = [
  { id: 'number', header: 'Number', kind: 'mono', sortable: true, value: (o) => o.number, render: (o) => <Link className="font-medium underline-offset-4 hover:underline" to={`/purchase-orders/${o.id}`}>{o.number}</Link> },
  { id: 'company', header: 'Company', sortable: true, value: (o) => o.company_name },
  { id: 'supplier', header: 'Supplier', sortable: true, value: (o) => o.supplier_name },
  { id: 'warehouse', header: 'Warehouse', value: (o) => o.warehouse_code, defaultHidden: true },
  { id: 'date', header: 'Date', kind: 'date', sortable: true, value: (o) => o.order_date },
  { id: 'status', header: 'Status', sortable: true, value: (o) => o.status, render: (o) => <StatusBadge status={o.status} /> },
  { id: 'total', header: 'Total (incl. tax)', kind: 'money', sortable: true, value: (o) => o.total, currency: (o) => o.currency },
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
  const reset = <T,>(set: (v: T) => void) => (v: T) => { set(v); setOffset(0) }

  return (
    <div className="space-y-6">
      <PageHeader eyebrow="Procurement" title="Purchase orders" description="Orders to suppliers, from draft to received."
        actions={<Button render={<Link to="/purchase-orders/new" />}>New purchase order</Button>} />
      <DataGrid
        caption="Purchase orders"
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
        empty={<EmptyState title="No purchase orders match" hint="Try a different search or status." />}
        toolbar={<>
          <div className="relative">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" aria-hidden />
            <Input aria-label="Search purchase orders" className="w-72 pl-8" placeholder="Search number or supplier" value={q} onChange={(e) => reset(setQ)(e.target.value)} />
          </div>
          <select aria-label="Filter by status" className="h-8 rounded-lg border bg-transparent px-2.5 text-sm" value={status} onChange={(e) => reset(setStatus)(e.target.value)}>
            <option value="">All statuses</option>
            {STATUSES.map((s) => <option key={s} value={s}>{s.replace('_', ' ')}</option>)}
          </select>
        </>}
      />
    </div>
  )
}
