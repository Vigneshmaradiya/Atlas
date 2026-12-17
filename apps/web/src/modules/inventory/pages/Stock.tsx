import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { useSearchParams } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { SearchField } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn, SortState } from '@/components/data-grid/types'
import { EmptyState, PageHeader } from '@/components/page'
import { Badge } from '@/components/ui/badge'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { formatDateTime, formatQty } from '@/lib/format'
import { cn } from '@/lib/utils'
import ReorderLevels from './ReorderLevels'
import { ProductCell } from '@/components/cells'

type Balance = components['schemas']['Balance']
type Movement = components['schemas']['Movement']

const product = (name: string, sku: string) => <ProductCell name={name} sku={sku} />

const BALANCE_COLUMNS: GridColumn<Balance>[] = [
  { id: 'product', header: 'Product', sortable: true, value: (b) => b.product_name, render: (b) => product(b.product_name, b.sku) },
  { id: 'warehouse', header: 'Warehouse', sortable: true, kind: 'mono', value: (b) => b.warehouse_code },
  { id: 'company', header: 'Company', sortable: true, value: (b) => b.company_name },
  { id: 'quantity', header: 'On hand', kind: 'number', sortable: true, value: (b) => b.quantity, render: (b) => <span className="font-medium">{formatQty(b.quantity)} {b.unit_code}</span> },
  { id: 'reserved', header: 'Reserved', kind: 'number', value: (b) => `${b.reserved} ${b.unit_code}` },
  { id: 'available', header: 'Available', kind: 'number', value: (b) => String(Math.round((Number(b.quantity) - Number(b.reserved)) * 10000) / 10000),
    render: (b) => { const v = Math.round((Number(b.quantity) - Number(b.reserved)) * 10000) / 10000; return <span className={v < 0 ? 'font-medium text-destructive' : ''}>{formatQty(v)} {b.unit_code}</span> } },
]

const MOVEMENT_COLUMNS: GridColumn<Movement>[] = [
  { id: 'when', header: 'When', kind: 'datetime', value: (m) => m.created_at, render: (m) => formatDateTime(m.created_at) },
  { id: 'product', header: 'Product', value: (m) => m.sku, kind: 'mono' },
  { id: 'warehouse', header: 'Warehouse', kind: 'mono', value: (m) => m.warehouse_code },
  { id: 'company', header: 'Company', value: (m) => m.company_name, defaultHidden: true },
  { id: 'type', header: 'Reason', value: (m) => m.movement_type, render: (m) => <Badge variant="neutral" className="capitalize">{m.movement_type} {m.source_type.replace('_', ' ')}</Badge> },
  { id: 'qty', header: 'Quantity', kind: 'number', value: (m) => m.quantity,
    render: (m) => <span className={cn('font-medium', Number(m.quantity) > 0 ? 'text-success' : 'text-destructive')}>{Number(m.quantity) > 0 ? '+' : ''}{formatQty(m.quantity)} {m.unit_code}</span> },
]

const PAGE = 25
const TABS = ['balances', 'movements', 'reorder'] as const

function Balances() {
  const [q, setQ] = useState('')
  const [offset, setOffset] = useState(0)
  const [limit, setLimit] = useState(PAGE)
  const [sort, setSort] = useState<SortState>(null)
  const reset = <T,>(set: (v: T) => void) => (v: T) => { set(v); setOffset(0) }
  const balances = useQuery({
    queryKey: ['stock', 'balances', q, offset, limit, sort], placeholderData: keepPreviousData,
    queryFn: () => ok(api.GET('/stock/balances', { params: { query: { q: q || undefined, limit, offset, sort: sort?.id, dir: sort ? (sort.desc ? 'desc' : 'asc') : undefined } } })),
  })
  return (
    <DataGrid cards caption="Stock balances" columns={BALANCE_COLUMNS} rows={balances.data?.items} getRowId={(b) => `${b.product_id}-${b.warehouse_id}`} loading={balances.isFetching} error={balances.error} onRetry={() => balances.refetch()}
      sort={sort} onSortChange={reset(setSort)} page={balances.data && { offset, limit, total: balances.data.total }} onPageChange={setOffset} onLimitChange={reset(setLimit)}
      empty={<EmptyState title="No stock yet" hint="Receive goods against an approved purchase order to see it here." />}
      toolbar={<SearchField label="Search stock" placeholder="Search product or warehouse" value={q} onSearch={reset(setQ)} />} />
  )
}

function Movements() {
  const [offset, setOffset] = useState(0)
  const [limit, setLimit] = useState(PAGE)
  const moves = useQuery({
    queryKey: ['stock', 'movements', offset, limit], placeholderData: keepPreviousData,
    queryFn: () => ok(api.GET('/stock/movements', { params: { query: { limit, offset } } })),
  })
  return (
    <DataGrid cards caption="Stock movement history" columns={MOVEMENT_COLUMNS} rows={moves.data?.items} getRowId={(m) => m.id} loading={moves.isFetching} error={moves.error} onRetry={() => moves.refetch()}
      page={moves.data && { offset, limit, total: moves.data.total }} onPageChange={setOffset} onLimitChange={(l) => { setLimit(l); setOffset(0) }}
      empty={<EmptyState title="No movements yet" hint="Every receipt, reversal and adjustment is recorded here and never edited." />} />
  )
}

export default function Stock() {
  const [params, setParams] = useSearchParams()
  const raw = params.get('tab')
  const tab = TABS.find((t) => t === raw) ?? 'balances'
  return (
    <div className="space-y-6">
      <PageHeader title="Stock" description="What you hold, where, and every movement that got it there. The ledger is append-only: mistakes are corrected by reversal." />
      <Tabs value={tab} onValueChange={(v) => setParams(v === 'balances' ? {} : { tab: String(v) }, { replace: true })}>
        <TabsList variant="line">
          <TabsTrigger value="balances">Balances</TabsTrigger>
          <TabsTrigger value="movements">Movement history</TabsTrigger>
          <TabsTrigger value="reorder">Reorder levels</TabsTrigger>
        </TabsList>
        <TabsContent value="balances" className="pt-3"><Balances /></TabsContent>
        <TabsContent value="movements" className="pt-3"><Movements /></TabsContent>
        <TabsContent value="reorder" className="pt-3"><ReorderLevels /></TabsContent>
      </Tabs>
    </div>
  )
}
