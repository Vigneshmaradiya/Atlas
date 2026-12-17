import { keepPreviousData, useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { allPages } from '@/api/all-pages'
import { OptionSelect, SearchField } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { EmptyState, PageHeader, StatusBadge } from '@/components/page'
import { StatusTabs } from '@/components/status-tabs'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { useMe } from '@/shell/me'
import type { components } from '@/api/schema'
import { ProductCell } from '@/components/cells'

type Row = components['schemas']['Reservation']
const STATUSES = ['active', 'fulfilled', 'released']
const label = (s: string) => s.charAt(0).toUpperCase() + s.slice(1)

export default function StockReservations() {
  const qc = useQueryClient()
  const { can } = useMe()
  const [q, setQ] = useState('')
  const [status, setStatus] = useState('')
  const [offset, setOffset] = useState(0)
  const [limit, setLimit] = useState(25)
  const [open, setOpen] = useState(false)
  const [form, setForm] = useState({ warehouseId: '', productId: '', quantity: '', reference: '', neededBy: '' })

  const list = useQuery({
    queryKey: ['stock-reservations', q, status, offset, limit],
    placeholderData: keepPreviousData,
    queryFn: () => ok(api.GET('/stock-reservations', { params: { query: { q: q || undefined, status: status || undefined, limit, offset } } })),
  })
  const warehouses = useQuery({ queryKey: ['warehouses'], queryFn: () => ok(api.GET('/warehouses')), enabled: open })
  const products = useQuery({
    queryKey: ['products', 'options'], enabled: open,
    queryFn: () => allPages((o) => ok(api.GET('/products', { params: { query: { limit: 200, offset: o, sort: 'name' } } }))),
  })
  const refresh = async () => {
    await qc.invalidateQueries({ queryKey: ['stock-reservations'] })
    await qc.invalidateQueries({ queryKey: ['stock'] })
  }
  const create = useMutation({
    mutationFn: () => ok(api.POST('/stock-reservations', { body: {
      warehouse_id: form.warehouseId || warehouseOptions[0]?.value || '',
      product_id: form.productId || productOptions[0]?.value || '',
      quantity: form.quantity, reference: form.reference, needed_by: form.neededBy || null,
    } })),
    onSuccess: async () => { setOpen(false); setForm({ warehouseId: '', productId: '', quantity: '', reference: '', neededBy: '' }); await refresh() },
  })
  const act = useMutation({
    mutationFn: ({ id, action }: { id: string; action: 'release' | 'fulfil' }) => ok(api.POST(`/stock-reservations/{id}/${action}`, { params: { path: { id } } })),
    onSuccess: refresh,
  })
  const warehouseOptions = (warehouses.data ?? []).filter((w) => w.active).map((w) => ({ value: w.id, label: `${w.name} (${w.code})` }))
  const productOptions = (products.data ?? []).filter((p) => p.active).map((p) => ({ value: p.id, label: `${p.name} (${p.sku}, ${p.unit_code})` }))

  const columns: GridColumn<Row>[] = [
    { id: 'number', header: 'Number', kind: 'mono', value: (r) => r.number },
    { id: 'product', header: 'Product', value: (r) => r.product_name, render: (r) => <ProductCell name={r.product_name} sku={r.sku} /> },
    { id: 'warehouse', header: 'Warehouse', kind: 'mono', value: (r) => r.warehouse_code },
    { id: 'quantity', header: 'Quantity', kind: 'number', value: (r) => `${r.quantity} ${r.unit_code}` },
    { id: 'reference', header: 'For', value: (r) => r.reference },
    { id: 'needed', header: 'Needed by', kind: 'date', value: (r) => r.needed_by ?? '' },
    { id: 'status', header: 'Status', value: (r) => r.status, render: (r) => <StatusBadge status={r.status} /> },
    ...(can('stock.reserve') || can('stock.issue') ? [{ id: 'actions', header: '', value: () => '',
      render: (r: Row) => r.status !== 'active' ? null : (
        <span className="flex gap-2">
          {can('stock.issue') && <Button size="sm" variant="outline" disabled={act.isPending} aria-label={`Issue ${r.number}`} onClick={() => act.mutate({ id: r.id, action: 'fulfil' })}>Issue</Button>}
          {can('stock.reserve') && <Button size="sm" variant="ghost" disabled={act.isPending} aria-label={`Release ${r.number}`} onClick={() => act.mutate({ id: r.id, action: 'release' })}>Release</Button>}
        </span>) } satisfies GridColumn<Row>] : []),
  ]
  const reset = <T,>(set: (v: T) => void) => (v: T) => { set(v); setOffset(0) }
  const tabs = [{ value: '', label: 'All' }, ...STATUSES.map((s) => ({ value: s, label: label(s) }))]

  return (
    <div className="space-y-6">
      <PageHeader title="Reservations" description="Stock set aside for a purpose. Issuing one takes the stock out of the warehouse; releasing it frees the stock again."
        actions={can('stock.reserve') && <Button onClick={() => { create.reset(); setOpen(true) }}>New reservation</Button>} />
      {act.error && <p role="alert" className="text-sm text-destructive">{act.error.message}</p>}
      <DataGrid cards
        caption="Reservations"
        columns={columns}
        rows={list.data?.items}
        getRowId={(r) => r.id}
        loading={list.isFetching}
        error={list.error}
        onRetry={() => list.refetch()}
        page={list.data && { offset, limit, total: list.data.total }}
        onPageChange={setOffset}
        onLimitChange={reset(setLimit)}
        empty={<EmptyState title="No reservations match" hint="Reserve stock to keep it from being moved or used elsewhere." />}
        tabs={<StatusTabs label="Reservation status" tabs={tabs} value={status} onChange={reset(setStatus)} />}
        toolbar={<SearchField label="Search reservations" placeholder="Search number, reference or SKU" value={q} onSearch={reset(setQ)} />}
      />
      <FormDialog title="New reservation" description="Sets stock aside. It is refused when more is asked for than is available." open={open} onOpenChange={setOpen}
        onSubmit={() => create.mutate()} pending={create.isPending} error={create.error} submitLabel="Reserve" disabled={!warehouseOptions.length || !productOptions.length}>
        <Field label="Warehouse"><OptionSelect label="Warehouse" className="w-full" value={form.warehouseId || warehouseOptions[0]?.value || ''} onChange={(v) => setForm({ ...form, warehouseId: v })} options={warehouseOptions} /></Field>
        <Field label="Product"><OptionSelect label="Product" className="w-full" value={form.productId || productOptions[0]?.value || ''} onChange={(v) => setForm({ ...form, productId: v })} options={productOptions} /></Field>
        <Field label="Quantity" htmlFor="rs-qty" hint="In the product's own unit."><Input id="rs-qty" inputMode="decimal" pattern="[0-9]+(\.[0-9]{1,4})?" required value={form.quantity} onChange={(e) => setForm({ ...form, quantity: e.target.value })} /></Field>
        <Field label="What it is for" htmlFor="rs-ref"><Input id="rs-ref" required maxLength={200} value={form.reference} onChange={(e) => setForm({ ...form, reference: e.target.value })} /></Field>
        <Field label="Needed by" htmlFor="rs-by"><Input id="rs-by" type="date" value={form.neededBy} onChange={(e) => setForm({ ...form, neededBy: e.target.value })} /></Field>
      </FormDialog>
    </div>
  )
}
