import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { OptionSelect } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { ActiveBadge, EmptyState, PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { useMe } from '@/shell/me'
import { useCompany } from '../../finance/CompanyPicker'

type CostCentre = components['schemas']['CostCentre']
const blank = { code: '', name: '', parentId: '' }

/** Orders parents before their children and returns each row's depth, so the tree reads as an indented list. */
function tree(rows: CostCentre[]): { row: CostCentre; depth: number }[] {
  const kids = new Map<string, CostCentre[]>()
  for (const r of rows) kids.set(r.parent_id ?? '', [...(kids.get(r.parent_id ?? '') ?? []), r])
  const out: { row: CostCentre; depth: number }[] = []
  const walk = (parent: string, depth: number) => {
    for (const r of kids.get(parent) ?? []) { out.push({ row: r, depth }); walk(r.id, depth + 1) }
  }
  walk('', 0)
  return out
}

export default function CostCentres() {
  const qc = useQueryClient()
  const { can } = useMe()
  const canWrite = can('cost_centre.write')
  const { companyId, picker } = useCompany()
  const [open, setOpen] = useState(false)
  const [form, setForm] = useState(blank)

  const list = useQuery({
    queryKey: ['cost-centres', companyId], enabled: !!companyId,
    queryFn: () => ok(api.GET('/cost-centres', { params: { query: { company_id: companyId } } })),
  })
  const refresh = () => qc.invalidateQueries({ queryKey: ['cost-centres'] })
  const create = useMutation({
    mutationFn: () => ok(api.POST('/cost-centres', { body: { company_id: companyId, code: form.code, name: form.name, parent_id: form.parentId || null } })),
    onSuccess: async () => { toast.success(`Cost centre ${form.code} added`); setOpen(false); setForm(blank); await refresh() },
  })
  const toggle = useMutation({
    mutationFn: (c: CostCentre) => ok(api.PUT('/cost-centres/{id}', { params: { path: { id: c.id } },
      body: { name: c.name, parent_id: c.parent_id, responsible_user_id: c.responsible_user_id, active: !c.active } })),
    onSuccess: refresh,
    onError: (e) => toast.error(e.message),
  })
  const rows = tree(list.data ?? [])
  const depth = new Map(rows.map((r) => [r.row.id, r.depth]))
  const byId = new Map((list.data ?? []).map((c) => [c.id, c]))

  const columns: GridColumn<CostCentre>[] = [
    { id: 'code', header: 'Code', kind: 'mono', value: (c) => c.code },
    { id: 'name', header: 'Name', value: (c) => c.name, render: (c) => <span style={{ paddingLeft: `${(depth.get(c.id) ?? 0) * 1.25}rem` }} className={c.parent_id ? '' : 'font-medium'}>{c.name}</span> },
    { id: 'parent', header: 'Parent', kind: 'mono', value: (c) => (c.parent_id ? byId.get(c.parent_id)?.code ?? '' : '') },
    { id: 'active', header: 'Status', value: (c) => (c.active ? 'Active' : 'Inactive'), render: (c) => <ActiveBadge active={c.active} /> },
    ...(canWrite ? [{ id: 'actions', header: '', value: () => '',
      render: (c: CostCentre) => <Button size="sm" variant="ghost" disabled={toggle.isPending} aria-label={`${c.active ? 'Deactivate' : 'Activate'} ${c.code}`} onClick={() => toggle.mutate(c)}>{c.active ? 'Deactivate' : 'Activate'}</Button> } satisfies GridColumn<CostCentre>] : []),
  ]

  return (
    <div className="space-y-6">
      <PageHeader title="Cost centres" description="Where costs are collected inside one company, arranged as a tree. Code cannot change once created; an inactive cost centre takes no new postings."
        actions={<>{picker}{canWrite && <Button disabled={!companyId} onClick={() => { create.reset(); setOpen(true) }}>New cost centre</Button>}</>} />
      <DataGrid cards caption="Cost centres" columns={columns} rows={rows.map((r) => r.row)} getRowId={(c) => c.id} loading={list.isFetching} error={list.error} onRetry={() => list.refetch()}
        empty={<EmptyState title="No cost centres yet" hint="Add one, then pick it on journal lines." />} />
      <FormDialog title="New cost centre" open={open} onOpenChange={setOpen} onSubmit={() => create.mutate()} pending={create.isPending} error={create.error} submitLabel="Add cost centre">
        <Field label="Code" htmlFor="cc-code"><Input id="cc-code" required maxLength={20} value={form.code} onChange={(e) => setForm({ ...form, code: e.target.value })} /></Field>
        <Field label="Name" htmlFor="cc-name"><Input id="cc-name" required maxLength={200} value={form.name} onChange={(e) => setForm({ ...form, name: e.target.value })} /></Field>
        <Field label="Parent"><OptionSelect label="Parent" className="w-full" value={form.parentId} onChange={(v) => setForm({ ...form, parentId: v })} options={[{ value: '', label: 'None' }, ...(list.data ?? []).filter((c) => c.active).map((c) => ({ value: c.id, label: `${c.code} ${c.name}` }))]} /></Field>
      </FormDialog>
    </div>
  )
}
