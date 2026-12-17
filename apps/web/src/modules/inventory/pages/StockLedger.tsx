import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { allPages } from '@/api/all-pages'
import type { components } from '@/api/schema'
import { DateField, OptionSelect } from '@/components/controls'
import { FilterBar, FilterField } from '@/components/filter-bar'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { EmptyState, PageHeader } from '@/components/page'
import { Badge } from '@/components/ui/badge'
import { formatDateTime, formatQty } from '@/lib/format'
import { cn } from '@/lib/utils'

type Row = components['schemas']['LedgerRow']

const TYPES = ['receipt', 'reversal', 'adjustment', 'transfer', 'issue']
const ALL = 'all'
const sign = (q: string) => (Number(q) > 0 ? '+' : '') + formatQty(q)

const COLUMNS: GridColumn<Row>[] = [
  { id: 'when', header: 'When', kind: 'datetime', value: (r) => r.created_at, render: (r) => formatDateTime(r.created_at) },
  { id: 'warehouse', header: 'Warehouse', kind: 'mono', value: (r) => r.warehouse_code },
  { id: 'type', header: 'Reason', value: (r) => `${r.movement_type} ${r.source_type.replace('_', ' ')}`, render: (r) => <Badge variant="neutral" className="capitalize">{r.movement_type} {r.source_type.replace('_', ' ')}</Badge> },
  { id: 'qty', header: 'Quantity', kind: 'number', value: (r) => r.quantity,
    render: (r) => <span className={cn('font-medium', Number(r.quantity) > 0 ? 'text-success' : 'text-destructive')}>{sign(r.quantity)} {r.unit_code}</span> },
  { id: 'balance', header: 'Balance', kind: 'number', value: (r) => r.balance, render: (r) => <span className="font-medium">{formatQty(r.balance)} {r.unit_code}</span> },
]

/** Every movement of one product with the stock after each, filterable and exportable. The ledger is append-only, so this is the audit trail of a quantity. */
export default function StockLedger() {
  const [productId, setProductId] = useState('')
  const [warehouseId, setWarehouseId] = useState(ALL)
  const [type, setType] = useState(ALL)
  const [from, setFrom] = useState('')
  const [to, setTo] = useState('')
  const [offset, setOffset] = useState(0)
  const [limit, setLimit] = useState(25)

  const products = useQuery({
    queryKey: ['products', 'options'],
    queryFn: () => allPages((o) => ok(api.GET('/products', { params: { query: { limit: 200, offset: o, sort: 'name' } } }))),
  })
  const warehouses = useQuery({ queryKey: ['warehouses'], queryFn: () => ok(api.GET('/warehouses')) })
  const productOptions = (products.data ?? []).map((p) => ({ value: p.id, label: `${p.name} (${p.sku})` }))
  const product = productId || productOptions[0]?.value || ''
  const warehouseOptions = [{ value: ALL, label: 'All warehouses' }, ...(warehouses.data ?? []).map((w) => ({ value: w.id, label: `${w.name} (${w.code})` }))]
  const typeOptions = [{ value: ALL, label: 'All types' }, ...TYPES.map((t) => ({ value: t, label: t.charAt(0).toUpperCase() + t.slice(1) }))]

  const query = (o: number, l: number) => ({
    product_id: product, warehouse_id: warehouseId === ALL ? undefined : warehouseId, movement_type: type === ALL ? undefined : type,
    from: from || undefined, to: to || undefined, limit: l, offset: o,
  })
  const ledger = useQuery({
    queryKey: ['stock', 'ledger', product, warehouseId, type, from, to, offset, limit], enabled: !!product, placeholderData: keepPreviousData,
    queryFn: () => ok(api.GET('/stock/ledger', { params: { query: query(offset, limit) } })),
  })
  const exportAll = async () => ({ rows: await allPages((o) => ok(api.GET('/stock/ledger', { params: { query: query(o, 200) } }))) })
  const reset = <T,>(set: (v: T) => void) => (v: T) => { set(v); setOffset(0) }
  const bad = !!from && !!to && from > to

  return (
    <div className="space-y-6">
      <PageHeader title="Stock ledger" description="Every movement of one product, oldest first, with the stock after each one. Filters hide rows but never change the balances." />
      <FilterBar label="Ledger filters">
        <FilterField label="Product" width="w-64"><OptionSelect label="Product" value={product} onChange={reset(setProductId)} options={productOptions} /></FilterField>
        <FilterField label="Warehouse" width="w-52"><OptionSelect label="Warehouse" value={warehouseId} onChange={reset(setWarehouseId)} options={warehouseOptions} /></FilterField>
        <FilterField label="Type" width="w-40"><OptionSelect label="Movement type" value={type} onChange={reset(setType)} options={typeOptions} /></FilterField>
        <FilterField label="From" width="w-40"><DateField value={from} onChange={reset(setFrom)} /></FilterField>
        <FilterField label="To" width="w-40"><DateField value={to} onChange={reset(setTo)} /></FilterField>
      </FilterBar>
      {bad && <p role="alert" className="text-sm text-destructive">From must not be after To.</p>}
      {from && ledger.data && <p className="text-sm text-muted-foreground">Opening balance before {from}: <span className="font-medium text-foreground">{ledger.data.opening_balance}</span></p>}
      <DataGrid cards caption="Stock ledger" columns={COLUMNS} exportAll={exportAll} rows={bad ? [] : ledger.data?.items} getRowId={(r) => r.id}
        loading={ledger.isFetching} error={ledger.error} onRetry={() => ledger.refetch()}
        page={ledger.data && { offset, limit, total: ledger.data.total }} onPageChange={setOffset} onLimitChange={reset(setLimit)}
        empty={<EmptyState title="No movements match" hint="Pick another product or widen the filters." />} />
    </div>
  )
}
