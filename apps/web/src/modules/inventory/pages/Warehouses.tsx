import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useMemo, useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok, done } from '@/api/call'
import type { components } from '@/api/schema'
import { OptionSelect, SearchField } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { ActiveBadge, EmptyState, PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { useMe } from '@/shell/me'
import { GuidePanel } from '@/components/guide'
import { warehouses as guide } from '@/help/lists'

type Warehouse = components['schemas']['Warehouse']

export default function Warehouses() {
  const qc = useQueryClient()
  const { can } = useMe()
  const canWrite = can('warehouse.write')
  const [q, setQ] = useState('')
  const [open, setOpen] = useState(false)
  const [form, setForm] = useState({ code: '', name: '', companyId: '' })

  const companies = useQuery({ queryKey: ['companies'], queryFn: () => ok(api.GET('/companies')), enabled: canWrite })
  const warehouses = useQuery({ queryKey: ['warehouses'], queryFn: () => ok(api.GET('/warehouses')) })
  const refresh = () => qc.invalidateQueries({ queryKey: ['warehouses'] })
  const companyOptions = (companies.data ?? []).map((c) => ({ value: c.id, label: c.name }))
  const create = useMutation({
    mutationFn: () => done(api.POST('/warehouses', { body: { code: form.code, name: form.name, company_id: form.companyId || companyOptions[0]?.value || '' } })),
    onSuccess: () => { toast.success(`${form.name} added`); setOpen(false); setForm({ code: '', name: '', companyId: '' }); return refresh() },
  })
  const toggle = useMutation({
    mutationFn: (w: Warehouse) => done(api.PATCH('/warehouses/{id}', { params: { path: { id: w.id } }, body: { active: !w.active } })),
    onSuccess: (_, w) => { toast.success(`${w.name} ${w.active ? 'deactivated' : 'activated'}`); return refresh() },
    onError: (e) => toast.error(e.message),
  })

  const columns = useMemo<GridColumn<Warehouse>[]>(() => [
    { id: 'code', header: 'Code', kind: 'mono', sortable: true, value: (w) => w.code },
    { id: 'name', header: 'Name', sortable: true, value: (w) => w.name, render: (w) => <span className="font-medium">{w.name}</span> },
    { id: 'company', header: 'Company', sortable: true, value: (w) => w.company_name },
    { id: 'status', header: 'Status', sortable: true, value: (w) => (w.active ? 'Active' : 'Inactive'), render: (w) => <ActiveBadge active={w.active} /> },
    ...(canWrite ? [{ id: 'actions', header: 'Actions', value: () => '', render: (w: Warehouse) => (
      <Button size="sm" variant="outline" disabled={toggle.isPending} onClick={() => toggle.mutate(w)}>{w.active ? 'Deactivate' : 'Activate'}</Button>) } satisfies GridColumn<Warehouse>] : []),
  ], [canWrite, toggle])
  const shown = warehouses.data?.filter((w) => `${w.code} ${w.name} ${w.company_name}`.toLowerCase().includes(q.trim().toLowerCase()))

  return (
    <div className="space-y-6">
      <PageHeader title="Warehouses" description="Where stock is held. Goods are received into a warehouse of the company that ordered them."
        actions={canWrite && <Button onClick={() => { create.reset(); setOpen(true) }}>Add warehouse</Button>} />
      <GuidePanel topic={guide} onUseExample={canWrite ? () => { create.reset(); setForm({ code: 'MAIN', name: 'Main warehouse', companyId: '' }); setOpen(true) } : undefined} />
      <DataGrid cards caption="Warehouses" columns={columns} rows={shown} getRowId={(w) => w.id} loading={warehouses.isFetching} error={warehouses.error} onRetry={() => warehouses.refetch()}
        empty={<EmptyState title="No warehouses yet" hint={canWrite ? 'A warehouse is a place where stock is held. Goods are received into one, so add one before receiving anything.' : undefined} action={canWrite ? <Button variant="outline" onClick={() => { create.reset(); setOpen(true) }}>Add the first warehouse</Button> : undefined} />}
        toolbar={<SearchField label="Search warehouses" placeholder="Search code, name or company" value={q} onSearch={setQ} />} />
      <FormDialog title="Add warehouse" open={open} onOpenChange={setOpen} onSubmit={() => create.mutate()} pending={create.isPending} error={create.error} submitLabel="Add warehouse" disabled={!companyOptions.length}>
        <div className="grid gap-4 sm:grid-cols-2">
          <Field label="Code" htmlFor="w-code"><Input id="w-code" value={form.code} onChange={(e) => setForm({ ...form, code: e.target.value })} maxLength={20} required /></Field>
          <Field label="Company"><OptionSelect label="Company" className="w-full" value={form.companyId || companyOptions[0]?.value || ''} onChange={(v) => setForm({ ...form, companyId: v })} options={companyOptions} /></Field>
          <div className="sm:col-span-2"><Field label="Name" htmlFor="w-name"><Input id="w-name" value={form.name} onChange={(e) => setForm({ ...form, name: e.target.value })} maxLength={200} required /></Field></div>
        </div>
      </FormDialog>
    </div>
  )
}
