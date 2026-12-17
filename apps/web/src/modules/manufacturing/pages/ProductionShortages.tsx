import { useQuery } from '@tanstack/react-query'
import { Link } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { EmptyState, PageHeader, StatusBadge } from '@/components/page'
import { ProductCell } from '@/components/cells'

type Row = components['schemas']['ShortageRow']

const COLUMNS: GridColumn<Row>[] = [
  { id: 'order', header: 'Order', kind: 'mono', value: (r) => r.order_number, render: (r) => <Link className="font-medium underline-offset-4 hover:underline" to={`/production-orders/${r.order_id}`}>{r.order_number}</Link> },
  { id: 'status', header: 'Status', value: (r) => r.order_status, render: (r) => <StatusBadge status={r.order_status} /> },
  { id: 'product', header: 'Component', value: (r) => r.product_name, render: (r) => <ProductCell name={r.product_name} sku={r.sku} /> },
  { id: 'wh', header: 'Warehouse', kind: 'mono', value: (r) => r.warehouse_code },
  { id: 'remaining', header: 'Still needed', kind: 'number', value: (r) => `${r.remaining} ${r.unit_code}` },
  { id: 'onhand', header: 'On hand', kind: 'number', value: (r) => `${r.on_hand} ${r.unit_code}` },
  { id: 'free', header: 'Free for this order', kind: 'number', value: (r) => `${r.free} ${r.unit_code}` },
  { id: 'short', header: 'Short by', kind: 'number', value: (r) => `${r.shortage} ${r.unit_code}` },
]

/** Each open order is judged alone; two orders competing for the same stock are not netted against each other. */
export default function ProductionShortages() {
  const list = useQuery({ queryKey: ['production-shortages', 'all'], queryFn: () => ok(api.GET('/production-shortages')) })
  return (
    <div className="space-y-6">
      <PageHeader title="Component shortages" description="Components of draft, released and in-progress orders that free stock does not cover. Free stock is on hand minus other reservations." />
      <DataGrid cards caption="Component shortages" columns={COLUMNS} rows={list.data} getRowId={(r) => `${r.order_id}-${r.product_id}`} loading={list.isFetching} error={list.error} onRetry={() => list.refetch()}
        empty={<EmptyState title="No shortages" hint="Every open order's components are covered by stock." />} />
    </div>
  )
}
