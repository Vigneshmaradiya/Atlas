import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { formatQty } from '@/lib/format'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { allPages } from '@/api/all-pages'
import { ok, done } from '@/api/call'
import type { components } from '@/api/schema'
import { OptionSelect } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { EmptyState, Section } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { useMe } from '@/shell/me'
import { ProductCell } from '@/components/cells'

type Low = components['schemas']['LowStock']

const COLUMNS: GridColumn<Low>[] = [
  { id: 'product', header: 'Product', sortable: true, value: (l) => l.product_name, render: (l) => <ProductCell name={l.product_name} sku={l.sku} /> },
  { id: 'warehouse', header: 'Warehouse', kind: 'mono', sortable: true, value: (l) => l.warehouse_code },
  { id: 'qty', header: 'On hand', kind: 'number', value: (l) => l.quantity, render: (l) => <span className="font-medium text-destructive">{l.quantity} {l.unit_code}</span> },
  { id: 'level', header: 'Reorder level', kind: 'number', value: (l) => l.level, render: (l) => `${formatQty(l.level)} ${l.unit_code}` },
]

/** Items at or below their reorder level, and a dialog to set a level. The list is computed live by the API. */
export default function ReorderLevels() {
  const qc = useQueryClient()
  const { can } = useMe()
  const canWrite = can('reorder_level.write')
  const [open, setOpen] = useState(false)
  const [form, setForm] = useState({ product: '', warehouse: '', level: '' })
  const low = useQuery({ queryKey: ['stock', 'low'], queryFn: () => ok(api.GET('/stock/low')) })
  const products = useQuery({ queryKey: ['products', 'options'], queryFn: () => allPages((offset) => ok(api.GET('/products', { params: { query: { active: true, limit: 200, offset, sort: 'name' } } }))), enabled: canWrite })
  const warehouses = useQuery({ queryKey: ['warehouses'], queryFn: () => ok(api.GET('/warehouses')), enabled: canWrite })
  const productOptions = (products.data ?? []).map((p) => ({ value: p.id, label: `${p.name} (${p.sku})` }))
  const warehouseOptions = (warehouses.data ?? []).map((w) => ({ value: w.id, label: `${w.name} (${w.code})` }))
  const save = useMutation({
    mutationFn: () => done(api.PUT('/reorder-levels', { body: { product_id: form.product || productOptions[0]?.value || '', warehouse_id: form.warehouse || warehouseOptions[0]?.value || '', level: form.level } })),
    onSuccess: () => { toast.success('Reorder level saved'); setOpen(false); setForm({ product: '', warehouse: '', level: '' }); return qc.invalidateQueries({ queryKey: ['stock', 'low'] }) },
  })
  return (
    <Section title="Needs reordering" description="Items at or below the level you set for their warehouse."
      actions={canWrite && <Button variant="outline" onClick={() => { save.reset(); setOpen(true) }}>Set reorder level</Button>}>
      <DataGrid cards caption="Items needing reorder" columns={COLUMNS} rows={low.data} getRowId={(l) => `${l.product_id}-${l.warehouse_id}`} loading={low.isFetching} error={low.error} onRetry={() => low.refetch()}
        columnPicker={false} empty={<EmptyState title="Nothing to reorder" hint="Everything is above its reorder level." />} />
      <FormDialog title="Set reorder level" description="You are warned when stock in this warehouse falls to this level." open={open} onOpenChange={setOpen} onSubmit={() => save.mutate()} pending={save.isPending} error={save.error} submitLabel="Save level" disabled={!productOptions.length || !warehouseOptions.length}>
        <Field label="Product"><OptionSelect label="Product" className="w-full" value={form.product || productOptions[0]?.value || ''} onChange={(v) => setForm({ ...form, product: v })} options={productOptions} /></Field>
        <Field label="Warehouse"><OptionSelect label="Warehouse" className="w-full" value={form.warehouse || warehouseOptions[0]?.value || ''} onChange={(v) => setForm({ ...form, warehouse: v })} options={warehouseOptions} /></Field>
        <Field label="Reorder level" htmlFor="rl-level" hint="In the product's own unit"><Input id="rl-level" inputMode="decimal" pattern="[0-9]+(\.[0-9]{1,4})?" required value={form.level} onChange={(e) => setForm({ ...form, level: e.target.value })} /></Field>
      </FormDialog>
    </Section>
  )
}
