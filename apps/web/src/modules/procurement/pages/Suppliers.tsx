import { keepPreviousData, useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useMemo, useState } from 'react'
import { Link } from 'react-router'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok, done } from '@/api/call'
import { allPages } from '@/api/all-pages'
import { runBulk } from '@/lib/bulk'
import type { components } from '@/api/schema'
import { SearchField } from '@/components/controls'
import { CustomFieldInputs } from '@/components/custom-fields'
import { customColumns, extensionsBody, useCustomFields, type CustomValues } from '@/components/custom-fields-lib'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn, SortState } from '@/components/data-grid/types'
import { StatusTabs } from '@/components/status-tabs'
import { Field, FormDialog } from '@/components/form'
import { ActiveBadge, EmptyState, PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { ConnectionBadge, InviteButton } from '@/components/partner'
import { linkOf, usePartnerLinks } from '@/lib/partner'
import { useMe } from '@/shell/me'
import { GuidePanel } from '@/components/guide'
import { suppliers as guide } from '@/help/lists'

type Supplier = components['schemas']['Supplier']

export default function Suppliers() {
  const qc = useQueryClient()
  const { can } = useMe()
  const canWrite = can('supplier.write')
  const [q, setQ] = useState('')
  const [open, setOpen] = useState(false)
  const [form, setForm] = useState({ code: '', name: '', email: '', phone: '' })
  const [ext, setExt] = useState<CustomValues>({})
  const defs = useCustomFields('supplier')
  const partners = usePartnerLinks()
  const set = (k: keyof typeof form) => (e: { target: { value: string } }) => setForm({ ...form, [k]: e.target.value })

  const [tab, setTab] = useState('') // '', 'active' or 'inactive'
  const [offset, setOffset] = useState(0)
  const [limit, setLimit] = useState(25)
  const [sort, setSort] = useState<SortState>(null)
  const reset = <T,>(set: (v: T) => void) => (v: T) => { set(v); setOffset(0) }
  const suppliers = useQuery({
    queryKey: ['suppliers', q, tab, offset, limit, sort],
    placeholderData: keepPreviousData,
    queryFn: () => ok(api.GET('/suppliers', {
      params: { query: { q: q || undefined, active: tab === '' ? undefined : tab === 'active', limit, offset, sort: sort?.id, dir: sort ? (sort.desc ? 'desc' : 'asc') : undefined } },
    })),
  })
  const counts = suppliers.data
  const tabs = [{ value: '', label: 'All', count: (counts?.active_count ?? 0) + (counts?.inactive_count ?? 0) },
    { value: 'active', label: 'Active', count: counts?.active_count ?? 0 }, { value: 'inactive', label: 'Inactive', count: counts?.inactive_count ?? 0 }]
  const refresh = () => qc.invalidateQueries({ queryKey: ['suppliers'] })
  const create = useMutation({
    mutationFn: () => done(api.POST('/suppliers', { body: { code: form.code, name: form.name, email: form.email || null, phone: form.phone || null, extensions: extensionsBody(defs.data, ext) } })),
    onSuccess: () => { toast.success(`${form.name} added`); setOpen(false); setForm({ code: '', name: '', email: '', phone: '' }); setExt({}); return refresh() },
  })
  const toggle = useMutation({
    mutationFn: (s: Supplier) => done(api.PATCH('/suppliers/{id}', { params: { path: { id: s.id } }, body: { active: !s.active } })),
    onSuccess: (_, s) => { toast.success(`${s.name} ${s.active ? 'deactivated' : 'activated'}`); return refresh() },
    onError: (e) => toast.error(e.message),
  })

  const EXPORT_MAX = 5000
  const exportAll = async () => {
    const rows = await allPages<Supplier>((o) => ok(api.GET('/suppliers', { params: { query: { q: q || undefined, active: tab === '' ? undefined : tab === 'active', limit: 200, offset: o, sort: sort?.id, dir: sort ? (sort.desc ? 'desc' : 'asc') : undefined } } })), EXPORT_MAX)
    return { rows, truncated: rows.length >= EXPORT_MAX && (counts?.total ?? 0) > EXPORT_MAX }
  }
  const bulk = canWrite ? (picked: Supplier[], clear: () => void) => {
    const run = async (active: boolean) => {
      const todo = picked.filter((s) => s.active !== active)
      if (todo.length === 0) { toast.info(`All selected suppliers are already ${active ? 'active' : 'inactive'}`); return }
      await runBulk(todo, active ? 'activated' : 'deactivated', (s) => done(api.PATCH('/suppliers/{id}', { params: { path: { id: s.id } }, body: { active } })))
      clear(); await refresh()
    }
    return <><Button size="sm" variant="outline" onClick={() => void run(true)}>Activate</Button><Button size="sm" variant="outline" onClick={() => void run(false)}>Deactivate</Button></>
  } : undefined

  const columns = useMemo<GridColumn<Supplier>[]>(() => [
    { id: 'code', header: 'Code', kind: 'mono', sortable: true, value: (s) => s.code },
    { id: 'name', header: 'Name', sortable: true, value: (s) => s.name, render: (s) => <Link to={`/suppliers/${s.id}`} className="font-medium hover:underline">{s.name}</Link> },
    { id: 'email', header: 'Email', value: (s) => s.email },
    { id: 'phone', header: 'Phone', value: (s) => s.phone },
    ...customColumns<Supplier>(defs.data),
    { id: 'status', header: 'Status', sortable: true, value: (s) => (s.active ? 'Active' : 'Inactive'), render: (s) => <ActiveBadge active={s.active} /> },
    ...(partners.data ? [{ id: 'connection', header: 'Atlas connection', value: (s: Supplier) => linkOf(partners.data, 'supplier', s.id)?.status ?? 'none',
      render: (s: Supplier) => <ConnectionBadge link={linkOf(partners.data, 'supplier', s.id)} /> } satisfies GridColumn<Supplier>] : []),
    ...(canWrite ? [{ id: 'actions', header: 'Actions', value: () => '', render: (s: Supplier) => (
      <span className="flex gap-2">
        <Button size="sm" variant="outline" disabled={toggle.isPending} onClick={() => toggle.mutate(s)}>{s.active ? 'Deactivate' : 'Activate'}</Button>
        {s.active && <InviteButton kind="supplier" party={s} link={linkOf(partners.data, 'supplier', s.id)} />}
      </span>) } satisfies GridColumn<Supplier>] : []),
  ], [canWrite, toggle, defs.data, partners.data])

  return (
    <div className="space-y-6">
      <PageHeader title="Suppliers" description="Who you buy from. Deactivate a supplier to stop new orders without losing history."
        actions={canWrite && <Button onClick={() => { create.reset(); setOpen(true) }}>Add supplier</Button>} />
      <GuidePanel topic={guide} onUseExample={canWrite ? () => { create.reset(); setForm({ code: 'SUP-001', name: 'Acme Metals', email: 'sales@acme.example', phone: '' }); setOpen(true) } : undefined} />
      <DataGrid cards caption="Suppliers" columns={columns} exportAll={exportAll} bulk={bulk} rows={suppliers.data?.items} getRowId={(s) => s.id} loading={suppliers.isFetching} error={suppliers.error} onRetry={() => suppliers.refetch()}
        sort={sort} onSortChange={reset(setSort)} page={suppliers.data && { offset, limit, total: suppliers.data.total }} onPageChange={setOffset} onLimitChange={reset(setLimit)}
        tabs={suppliers.data && <StatusTabs label="Supplier status" tabs={tabs} value={tab} onChange={reset(setTab)} />}
        empty={<EmptyState title={q || tab ? 'No suppliers match' : 'No suppliers yet'} hint={q || tab ? 'Try a different search or tab.' : canWrite ? 'A supplier is who you buy from. Every purchase order names one, so add the first one before raising an order.' : undefined} action={!q && !tab && canWrite ? <Button variant="outline" onClick={() => { create.reset(); setOpen(true) }}>Add the first supplier</Button> : undefined} />}
        toolbar={<SearchField label="Search suppliers" placeholder="Search code, name or email" value={q} onSearch={reset(setQ)} />} />
      <FormDialog title="Add supplier" open={open} onOpenChange={setOpen} onSubmit={() => create.mutate()} pending={create.isPending} error={create.error} submitLabel="Add supplier">
        <div className="grid gap-4 sm:grid-cols-2">
          <Field label="Code" htmlFor="s-code" hint="Short and unique, such as STEELCO"><Input id="s-code" value={form.code} onChange={set('code')} maxLength={20} required /></Field>
          <Field label="Name" htmlFor="s-name"><Input id="s-name" value={form.name} onChange={set('name')} maxLength={200} required /></Field>
          <Field label="Email" htmlFor="s-email"><Input id="s-email" type="email" value={form.email} onChange={set('email')} /></Field>
          <Field label="Phone" htmlFor="s-phone"><Input id="s-phone" value={form.phone} onChange={set('phone')} maxLength={30} /></Field>
          <CustomFieldInputs defs={defs.data} values={ext} onChange={setExt} />
        </div>
      </FormDialog>
    </div>
  )
}
