import { keepPreviousData, useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useMemo, useState } from 'react'
import { Link } from 'react-router'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok, done } from '@/api/call'
import { allPages } from '@/api/all-pages'
import { runBulk } from '@/lib/bulk'
import type { components } from '@/api/schema'
import { OptionSelect, SearchField } from '@/components/controls'
import { CustomFieldInputs } from '@/components/custom-fields'
import { customColumns, extensionsBody, useCustomFields, type CustomValues } from '@/components/custom-fields-lib'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn, SortState } from '@/components/data-grid/types'
import { StatusTabs } from '@/components/status-tabs'
import { Field, FormDialog } from '@/components/form'
import { ActiveBadge, EmptyState, PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { useMe } from '@/shell/me'
import { GuidePanel } from '@/components/guide'
import { products as guide } from '@/help/lists'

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
  const [tab, setTab] = useState('') // '', 'active' or 'inactive'
  const [offset, setOffset] = useState(0)
  const [limit, setLimit] = useState(25)
  const [sort, setSort] = useState<SortState>(null)
  const reset = <T,>(set: (v: T) => void) => (v: T) => { set(v); setOffset(0) }
  const products = useQuery({
    queryKey: ['products', q, tab, offset, limit, sort],
    placeholderData: keepPreviousData,
    queryFn: () => ok(api.GET('/products', {
      params: { query: { q: q || undefined, active: tab === '' ? undefined : tab === 'active', limit, offset, sort: sort?.id, dir: sort ? (sort.desc ? 'desc' : 'asc') : undefined } },
    })),
  })
  const counts = products.data
  const tabs = [{ value: '', label: 'All', count: (counts?.active_count ?? 0) + (counts?.inactive_count ?? 0) },
    { value: 'active', label: 'Active', count: counts?.active_count ?? 0 }, { value: 'inactive', label: 'Inactive', count: counts?.inactive_count ?? 0 }]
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

  const EXPORT_MAX = 5000
  const exportAll = async () => {
    const rows = await allPages<Product>((o) => ok(api.GET('/products', { params: { query: { q: q || undefined, active: tab === '' ? undefined : tab === 'active', limit: 200, offset: o, sort: sort?.id, dir: sort ? (sort.desc ? 'desc' : 'asc') : undefined } } })), EXPORT_MAX)
    return { rows, truncated: rows.length >= EXPORT_MAX && (counts?.total ?? 0) > EXPORT_MAX }
  }
  const bulk = canWrite ? (picked: Product[], clear: () => void) => {
    const run = async (active: boolean) => {
      const todo = picked.filter((p) => p.active !== active)
      if (todo.length === 0) { toast.info(`All selected products are already ${active ? 'active' : 'inactive'}`); return }
      await runBulk(todo, active ? 'activated' : 'deactivated', (p) => done(api.PATCH('/products/{id}', { params: { path: { id: p.id } }, body: { active } })))
      clear(); await refresh()
    }
    return <><Button size="sm" variant="outline" onClick={() => void run(true)}>Activate</Button><Button size="sm" variant="outline" onClick={() => void run(false)}>Deactivate</Button></>
  } : undefined

  const columns = useMemo<GridColumn<Product>[]>(() => [
    { id: 'sku', header: 'SKU', kind: 'mono', sortable: true, value: (p) => p.sku },
    { id: 'name', header: 'Name', sortable: true, value: (p) => p.name, render: (p) => <Link to={`/products/${p.id}`} className="font-medium hover:underline">{p.name}</Link> },
    { id: 'unit', header: 'Counted in', sortable: true, value: (p) => p.unit_code },
    ...customColumns<Product>(defs.data),
    { id: 'status', header: 'Status', sortable: true, value: (p) => (p.active ? 'Active' : 'Inactive'), render: (p) => <ActiveBadge active={p.active} /> },
    ...(canWrite ? [{ id: 'actions', header: 'Actions', value: () => '', render: (p: Product) => (
      <Button size="sm" variant="outline" disabled={toggle.isPending} onClick={() => toggle.mutate(p)}>{p.active ? 'Deactivate' : 'Activate'}</Button>) } satisfies GridColumn<Product>] : []),
  ], [canWrite, toggle, defs.data])

  return (
    <div className="space-y-6">
      <PageHeader title="Products" description="Items you buy and stock. Each product is counted in one unit; orders can use other units that convert to it."
        actions={canWrite && <Button onClick={() => { create.reset(); setOpen(true) }}>Add product</Button>} />
      <GuidePanel topic={guide} onUseExample={canWrite ? () => { create.reset(); setForm({ sku: 'BOLT-M8', name: 'M8 bolt', unitId: units.data?.find((u) => u.code === 'PCS')?.id ?? '' }); setOpen(true) } : undefined} />
      <DataGrid cards caption="Products" columns={columns} exportAll={exportAll} bulk={bulk} rows={products.data?.items} getRowId={(p) => p.id} loading={products.isFetching} error={products.error} onRetry={() => products.refetch()}
        sort={sort} onSortChange={reset(setSort)} page={products.data && { offset, limit, total: products.data.total }} onPageChange={setOffset} onLimitChange={reset(setLimit)}
        tabs={products.data && <StatusTabs label="Product status" tabs={tabs} value={tab} onChange={reset(setTab)} />}
        empty={<EmptyState title={q || tab ? 'No products match' : 'No products yet'} hint={q || tab ? 'Try a different search or tab.' : canWrite ? 'A product is an item you buy, stock or sell. Each is counted in one unit, such as pieces. Add one to put it on an order.' : undefined} action={!q && !tab && canWrite ? <Button variant="outline" onClick={() => { create.reset(); setOpen(true) }}>Add the first product</Button> : undefined} />}
        toolbar={<SearchField label="Search products" placeholder="Search SKU or name" value={q} onSearch={reset(setQ)} />} />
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
