import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useMemo, useState } from 'react'
import { Link } from 'react-router'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok, done } from '@/api/call'
import type { components } from '@/api/schema'
import { OptionSelect, SearchField } from '@/components/controls'
import { CustomFieldInputs, customColumns, extensionsBody, useCustomFields, type CustomValues } from '@/components/custom-fields'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { ActiveBadge, EmptyState, PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { useMe } from '@/shell/me'

type Product = components['schemas']['Product']

export default function Products() {
  const qc = useQueryClient()
  const { can } = useMe()
  const canWrite = can('product.write')
  const [q, setQ] = useState('')
  const [open, setOpen] = useState(false)
  const [form, setForm] = useState({ sku: '', name: '', unitId: '' })
  const [ext, setExt] = useState<CustomValues>({})
  const defs = useCustomFields('product')

  const units = useQuery({ queryKey: ['units'], queryFn: () => ok(api.GET('/units')) })
  const products = useQuery({ queryKey: ['products'], queryFn: () => ok(api.GET('/products')) })
  const refresh = () => qc.invalidateQueries({ queryKey: ['products'] })
  const unitOptions = (units.data ?? []).map((u) => ({ value: u.id, label: u.code }))
  const create = useMutation({
    mutationFn: () => done(api.POST('/products', { body: { sku: form.sku, name: form.name, unit_id: form.unitId || unitOptions[0]?.value || '', extensions: extensionsBody(defs.data, ext) } })),
    onSuccess: () => { toast.success(`${form.name} added`); setOpen(false); setForm({ sku: '', name: '', unitId: '' }); setExt({}); return refresh() },
  })
  const toggle = useMutation({
    mutationFn: (p: Product) => done(api.PATCH('/products/{id}', { params: { path: { id: p.id } }, body: { active: !p.active } })),
    onSuccess: (_, p) => { toast.success(`${p.name} ${p.active ? 'deactivated' : 'activated'}`); return refresh() },
    onError: (e) => toast.error(e.message),
  })

  const columns = useMemo<GridColumn<Product>[]>(() => [
    { id: 'sku', header: 'SKU', kind: 'mono', sortable: true, value: (p) => p.sku },
    { id: 'name', header: 'Name', sortable: true, value: (p) => p.name, render: (p) => <Link to={`/products/${p.id}`} className="font-medium hover:underline">{p.name}</Link> },
    { id: 'unit', header: 'Counted in', sortable: true, value: (p) => p.unit_code },
    ...customColumns<Product>(defs.data),
    { id: 'status', header: 'Status', sortable: true, value: (p) => (p.active ? 'Active' : 'Inactive'), render: (p) => <ActiveBadge active={p.active} /> },
    ...(canWrite ? [{ id: 'actions', header: 'Actions', value: () => '', render: (p: Product) => (
      <Button size="sm" variant="outline" disabled={toggle.isPending} onClick={() => toggle.mutate(p)}>{p.active ? 'Deactivate' : 'Activate'}</Button>) } satisfies GridColumn<Product>] : []),
  ], [canWrite, toggle, defs.data])
  const shown = products.data?.filter((p) => `${p.sku} ${p.name}`.toLowerCase().includes(q.trim().toLowerCase()))

  return (
    <div className="space-y-6">
      <PageHeader title="Products" description="Items you buy and stock. Each product is counted in one unit; orders can use other units that convert to it."
        actions={canWrite && <Button onClick={() => { create.reset(); setOpen(true) }}>Add product</Button>} />
      <DataGrid caption="Products" columns={columns} rows={shown} getRowId={(p) => p.id} loading={products.isFetching} error={products.error} onRetry={() => products.refetch()}
        empty={<EmptyState title="No products yet" hint={canWrite ? 'Add a product to order and stock it.' : undefined} />}
        toolbar={<SearchField label="Search products" placeholder="Search SKU or name" value={q} onSearch={setQ} />} />
      <FormDialog title="Add product" open={open} onOpenChange={setOpen} onSubmit={() => create.mutate()} pending={create.isPending} error={create.error} submitLabel="Add product" disabled={!unitOptions.length}>
        <div className="grid gap-4 sm:grid-cols-2">
          <Field label="SKU" htmlFor="p-sku" hint="Your own item code"><Input id="p-sku" value={form.sku} onChange={(e) => setForm({ ...form, sku: e.target.value })} maxLength={40} required /></Field>
          <Field label="Counted in"><OptionSelect label="Unit" className="w-full" value={form.unitId || unitOptions[0]?.value || ''} onChange={(v) => setForm({ ...form, unitId: v })} options={unitOptions} /></Field>
          <div className="sm:col-span-2"><Field label="Name" htmlFor="p-name"><Input id="p-name" value={form.name} onChange={(e) => setForm({ ...form, name: e.target.value })} maxLength={200} required /></Field></div>
          <CustomFieldInputs defs={defs.data} values={ext} onChange={setExt} />
        </div>
      </FormDialog>
    </div>
  )
}
