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
import { useCompany } from '../CompanyPicker'

type Account = components['schemas']['Account']
const TYPES = ['asset', 'liability', 'equity', 'income', 'expense']
const blank = { code: '', name: '', accountType: 'asset', postable: 'yes', parentId: '', requiresCc: 'no' }

export default function Accounts() {
  const qc = useQueryClient()
  const { can } = useMe()
  const canWrite = can('account.write')
  const { companyId, picker } = useCompany()
  const [open, setOpen] = useState(false)
  const [form, setForm] = useState(blank)

  const list = useQuery({
    queryKey: ['accounts', companyId], enabled: !!companyId,
    queryFn: () => ok(api.GET('/accounts', { params: { query: { company_id: companyId } } })),
  })
  const refresh = () => qc.invalidateQueries({ queryKey: ['accounts'] })
  const headers = (list.data ?? []).filter((a) => !a.postable && a.active)
  const create = useMutation({
    mutationFn: () => ok(api.POST('/accounts', { body: {
      company_id: companyId, code: form.code, name: form.name, account_type: form.accountType,
      postable: form.postable === 'yes', parent_id: form.parentId || null,
      requires_cost_centre: form.accountType === 'expense' && form.requiresCc === 'yes',
    } })),
    onSuccess: async () => { toast.success(`Account ${form.code} added`); setOpen(false); setForm(blank); await refresh() },
  })
  const template = useMutation({
    mutationFn: () => ok(api.POST('/accounts/template', { body: { company_id: companyId } })),
    onSuccess: async () => { toast.success('Starter chart added'); await refresh() },
    onError: (e) => toast.error(e.message),
  })
  const toggle = useMutation({
    mutationFn: (a: Account) => ok(api.PATCH('/accounts/{id}', { params: { path: { id: a.id } }, body: { active: !a.active } })),
    onSuccess: refresh,
    onError: (e) => toast.error(e.message),
  })
  const byId = new Map((list.data ?? []).map((a) => [a.id, a]))

  const columns: GridColumn<Account>[] = [
    { id: 'code', header: 'Code', kind: 'mono', value: (a) => a.code },
    { id: 'name', header: 'Name', value: (a) => a.name, render: (a) => <span className={a.parent_id ? 'pl-4' : 'font-medium'}>{a.name}</span> },
    { id: 'type', header: 'Type', value: (a) => a.account_type },
    { id: 'kind', header: 'Kind', value: (a) => (a.postable ? 'Posting' : 'Header') },
    { id: 'parent', header: 'Parent', kind: 'mono', value: (a) => (a.parent_id ? byId.get(a.parent_id)?.code ?? '' : '') },
    { id: 'cc', header: 'Cost centre', value: (a) => (a.requires_cost_centre ? 'Required' : '') },
    { id: 'active', header: 'Status', value: (a) => (a.active ? 'Active' : 'Inactive'), render: (a) => <ActiveBadge active={a.active} /> },
    ...(canWrite ? [{ id: 'actions', header: '', value: () => '',
      render: (a: Account) => <Button size="sm" variant="ghost" disabled={toggle.isPending} aria-label={`${a.active ? 'Deactivate' : 'Activate'} ${a.code}`} onClick={() => toggle.mutate(a)}>{a.active ? 'Deactivate' : 'Activate'}</Button> } satisfies GridColumn<Account>] : []),
  ]
  const empty = list.data?.length === 0

  return (
    <div className="space-y-6">
      <PageHeader title="Accounts" description="The chart of accounts for one company. Header accounts group others and take no postings. Code and type cannot change once created."
        actions={<>
          {picker}
          {canWrite && empty && <Button variant="outline" disabled={template.isPending} onClick={() => template.mutate()}>Add starter chart</Button>}
          {canWrite && <Button disabled={!companyId} onClick={() => { create.reset(); setOpen(true) }}>New account</Button>}
        </>} />
      <p className="max-w-3xl text-xs text-muted-foreground">The starter chart is a small generic example, not a statutory chart of accounts for any country. Edit it to suit your business and your accountant's advice.</p>
      <DataGrid cards caption="Accounts" columns={columns} rows={list.data} getRowId={(a) => a.id} loading={list.isFetching} error={list.error} onRetry={() => list.refetch()}
        empty={<EmptyState title="No accounts yet" hint="Add the starter chart or create accounts one by one." />} />
      <FormDialog title="New account" open={open} onOpenChange={setOpen} onSubmit={() => create.mutate()} pending={create.isPending} error={create.error} submitLabel="Add account">
        <Field label="Code" htmlFor="ac-code"><Input id="ac-code" required maxLength={20} value={form.code} onChange={(e) => setForm({ ...form, code: e.target.value })} /></Field>
        <Field label="Name" htmlFor="ac-name"><Input id="ac-name" required maxLength={200} value={form.name} onChange={(e) => setForm({ ...form, name: e.target.value })} /></Field>
        <Field label="Type"><OptionSelect label="Type" className="w-full" value={form.accountType} onChange={(v) => setForm({ ...form, accountType: v })} options={TYPES.map((t) => ({ value: t, label: t.charAt(0).toUpperCase() + t.slice(1) }))} /></Field>
        {form.accountType === 'expense' && <Field label="Cost centre on postings"><OptionSelect label="Cost centre on postings" className="w-full" value={form.requiresCc} onChange={(v) => setForm({ ...form, requiresCc: v })} options={[{ value: 'no', label: 'Optional' }, { value: 'yes', label: 'Required' }]} /></Field>}
        <Field label="Kind"><OptionSelect label="Kind" className="w-full" value={form.postable} onChange={(v) => setForm({ ...form, postable: v })} options={[{ value: 'yes', label: 'Posting account' }, { value: 'no', label: 'Header account' }]} /></Field>
        <Field label="Parent"><OptionSelect label="Parent" className="w-full" value={form.parentId} onChange={(v) => setForm({ ...form, parentId: v })} options={[{ value: '', label: 'None' }, ...headers.map((a) => ({ value: a.id, label: `${a.code} ${a.name}` }))]} /></Field>
      </FormDialog>
    </div>
  )
}
