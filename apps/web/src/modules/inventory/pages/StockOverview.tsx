import { useQuery } from '@tanstack/react-query'
import { api } from '@/api/client'
import { formatQty } from '@/lib/format'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { EmptyState, PageHeader } from '@/components/page'
import { EntityCell } from '@/components/cells'

type Row = components['schemas']['WarehouseOverview']

const COLUMNS: GridColumn<Row>[] = [
  { id: 'warehouse', header: 'Warehouse', value: (r) => r.warehouse_code, render: (r) => <EntityCell name={r.warehouse_name} code={r.warehouse_code} /> },
  { id: 'company', header: 'Company', value: (r) => r.company_name },
  { id: 'products', header: 'Products held', kind: 'number', value: (r) => r.products },
  { id: 'on_hand', header: 'On hand', kind: 'number', value: (r) => r.on_hand },
  { id: 'reserved', header: 'Reserved', kind: 'number', value: (r) => r.reserved },
  { id: 'available', header: 'Available', kind: 'number', value: (r) => r.available, render: (r) => <span className={Number(r.available) < 0 ? 'font-medium text-destructive' : ''}>{formatQty(r.available)}</span> },
  { id: 'below', header: 'Below reorder level', kind: 'number', value: (r) => r.below_reorder, render: (r) => <span className={r.below_reorder > 0 ? 'font-medium text-destructive' : ''}>{r.below_reorder}</span> },
]

/** One line per warehouse. Quantities add up units across products, so read them as a size, not a weight. */
export default function StockOverview() {
  const rows = useQuery({ queryKey: ['stock', 'overview'], queryFn: () => ok(api.GET('/stock/overview')) })
  return (
    <div className="space-y-6">
      <PageHeader title="Stock overview" description="What each warehouse holds, how much of it is spoken for, and how many products have fallen to their reorder level. No values: valuation needs finance." />
      <DataGrid cards caption="Stock overview by warehouse" columns={COLUMNS} rows={rows.data} getRowId={(r) => r.warehouse_id} loading={rows.isFetching} error={rows.error} onRetry={() => rows.refetch()}
        exportAll={async () => ({ rows: rows.data ?? [] })}
        empty={<EmptyState title="No warehouses yet" hint="Add a warehouse, then receive goods into it." />} />
    </div>
  )
}
