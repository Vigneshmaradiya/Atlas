import { keepPreviousData, useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { Link, useNavigate } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { OptionSelect, SearchField } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { EmptyState, PageHeader, StatusBadge } from '@/components/page'
import { StatusTabs } from '@/components/status-tabs'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { useMe } from '@/shell/me'

type Row = components['schemas']['ProductionOrder']
const STATUSES = ['draft', 'released', 'in_progress', 'completed', 'cancelled']
const label = (s: string) => s.charAt(0).toUpperCase() + s.slice(1).replace('_', ' ')

export default function ProductionOrders() {
  const qc = useQueryClient()
  const navigate = useNavigate()
  const { can } = useMe()
  const [q, setQ] = useState('')
  const [status, setStatus] = useState('')
  const [offset, setOffset] = useState(0)
  const [limit, setLimit] = useState(25)
  const [open, setOpen] = useState(false)
  const [form, setForm] = useState({ productId: '', warehouseId: '', quantity: '', dueDate: '' })

  const list = useQuery({
    queryKey: ['production-orders', q, status, offset, limit],
    placeholderData: keepPreviousData,
    queryFn: () => ok(api.GET('/production-orders', { params: { query: { q: q || undefined, status: status || undefined, limit, offset } } })),
  })
  const warehouses = useQuery({ queryKey: ['warehouses'], queryFn: () => ok(api.GET('/warehouses')), enabled: open })
  const boms = useQuery({ queryKey: ['boms'], queryFn: () => ok(api.GET('/boms')), enabled: open })
  const warehouseOptions = (warehouses.data ?? []).filter((w) => w.active).map((w) => ({ value: w.id, label: `${w.name} (${w.code})` }))
  // Only products that have a bill of materials can be produced.
  const productOptions = [...new Map((boms.data ?? []).map((b) => [b.product_id, { value: b.product_id, label: `${b.product_name} (${b.sku})` }])).values()]
  const create = useMutation({
    mutationFn: () => ok(api.POST('/production-orders', { body: {
      product_id: form.productId || productOptions[0]?.value || '',
      warehouse_id: form.warehouseId || warehouseOptions[0]?.value || '',
      quantity: form.quantity, due_date: form.dueDate || null,
    } })),
    onSuccess: async (o) => {
      setOpen(false)
      setForm({ productId: '', warehouseId: '', quantity: '', dueDate: '' })
      await qc.invalidateQueries({ queryKey: ['production-orders'] })
      navigate(`/production-orders/${o.order.id}`)
    },
  })

  const columns: GridColumn<Row>[] = [
    { id: 'number', header: 'Number', kind: 'mono', value: (r) => r.number, render: (r) => <Link className="font-medium underline-offset-4 hover:underline" to={`/production-orders/${r.id}`}>{r.number}</Link> },
    { id: 'product', header: 'Product', value: (r) => r.product_name, render: (r) => <span>{r.product_name} <span className="font-mono text-xs text-muted-foreground">{r.sku}</span></span> },
    { id: 'planned', header: 'Planned', kind: 'number', value: (r) => `${r.quantity_planned} ${r.unit_code}` },
    { id: 'produced', header: 'Produced', kind: 'number', value: (r) => `${r.quantity_produced} ${r.unit_code}` },
    { id: 'warehouse', header: 'Component warehouse', kind: 'mono', value: (r) => r.warehouse_code },
    { id: 'due', header: 'Due', kind: 'date', value: (r) => r.due_date ?? '' },
    { id: 'status', header: 'Status', value: (r) => r.status, render: (r) => <StatusBadge status={r.status} /> },
  ]
  const reset = <T,>(set: (v: T) => void) => (v: T) => { set(v); setOffset(0) }
  const tabs = [{ value: '', label: 'All' }, ...STATUSES.map((s) => ({ value: s, label: label(s) }))]

  return (
    <div className="space-y-6">
      <PageHeader title="Production orders" description="Make a quantity of a finished product from its bill of materials. Releasing reserves the components; completing takes them out and receives the product."
        actions={<>
          <Button variant="outline" render={<Link to="/production-shortages" />}>Shortages</Button>
          {can('production_order.write') && <Button onClick={() => { create.reset(); setOpen(true) }}>New production order</Button>}
        </>} />
      <DataGrid
        caption="Production orders"
        columns={columns}
        rows={list.data?.items}
        getRowId={(r) => r.id}
        loading={list.isFetching}
        error={list.error}
        onRetry={() => list.refetch()}
        page={list.data && { offset, limit, total: list.data.total }}
        onPageChange={setOffset}
        onLimitChange={reset(setLimit)}
        empty={<EmptyState title="No production orders match" hint="Add a bill of materials first, then plan an order." />}
        tabs={<StatusTabs label="Production order status" tabs={tabs} value={status} onChange={reset(setStatus)} />}
        toolbar={<SearchField label="Search production orders" placeholder="Search number or SKU" value={q} onSearch={reset(setQ)} />}
      />
      <FormDialog title="New production order" description="A draft. It copies the product's current bill of materials." open={open} onOpenChange={setOpen}
        onSubmit={() => create.mutate()} pending={create.isPending} error={create.error} submitLabel="Create order" disabled={!warehouseOptions.length || !productOptions.length}>
        <Field label="Product"><OptionSelect label="Product" className="w-full" value={form.productId || productOptions[0]?.value || ''} onChange={(v) => setForm({ ...form, productId: v })} options={productOptions} /></Field>
        <Field label="Component warehouse"><OptionSelect label="Component warehouse" className="w-full" value={form.warehouseId || warehouseOptions[0]?.value || ''} onChange={(v) => setForm({ ...form, warehouseId: v })} options={warehouseOptions} /></Field>
        <Field label="Quantity" htmlFor="po-qty" hint="In the finished product's unit."><Input id="po-qty" inputMode="decimal" pattern="[0-9]+(\.[0-9]{1,4})?" required value={form.quantity} onChange={(e) => setForm({ ...form, quantity: e.target.value })} /></Field>
        <Field label="Due" htmlFor="po-due"><Input id="po-due" type="date" value={form.dueDate} onChange={(e) => setForm({ ...form, dueDate: e.target.value })} /></Field>
      </FormDialog>
    </div>
  )
}
