import { keepPreviousData, useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useMemo, useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok, done } from '@/api/call'
import { allPages } from '@/api/all-pages'
import type { components } from '@/api/schema'
import { SearchField } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { StatusTabs } from '@/components/status-tabs'
import { Field, FormDialog } from '@/components/form'
import { ActiveBadge, EmptyState, PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { formatMoney } from '@/lib/format'
import { ConnectionBadge, InviteButton } from '@/components/partner'
import { linkOf, usePartnerLinks } from '@/lib/partner'
import { useMe } from '@/shell/me'
import { GuidePanel } from '@/components/guide'
import { customers as guide } from '@/help/lists'

type Customer = components['schemas']['Customer']
const blank = { code: '', name: '', email: '', phone: '', terms: '0', limit: '' }

/** Who the company sells to. A credit limit of 0 means no credit; leaving it empty means no limit. */
export default function Customers() {
  const qc = useQueryClient()
  const { can } = useMe()
  const canWrite = can('customer.write')
  const partners = usePartnerLinks()
  const [q, setQ] = useState('')
  const [tab, setTab] = useState('') // '', 'active' or 'inactive'
  const [offset, setOffset] = useState(0)
  const [limit, setLimit] = useState(25)
  const [editing, setEditing] = useState<Customer | 'new' | null>(null)
  const [form, setForm] = useState(blank)
  const set = (k: keyof typeof blank) => (e: { target: { value: string } }) => setForm({ ...form, [k]: e.target.value })
  const reset = <T,>(s: (v: T) => void) => (v: T) => { s(v); setOffset(0) }
  const active = tab === '' ? undefined : tab === 'active'

  const customers = useQuery({
    queryKey: ['customers', q, tab, offset, limit],
    placeholderData: keepPreviousData,
    queryFn: () => ok(api.GET('/customers', { params: { query: { q: q || undefined, active, limit, offset } } })),
  })
  const refresh = () => qc.invalidateQueries({ queryKey: ['customers'] })
  const openDialog = (c: Customer | 'new') => {
    save.reset()
    setForm(c === 'new' ? blank : { code: c.code, name: c.name, email: c.email ?? '', phone: c.phone ?? '', terms: String(c.payment_terms_days), limit: c.credit_limit ?? '' })
    setEditing(c)
  }
  const save = useMutation({
    mutationFn: () => {
      const terms = Number(form.terms)
      if (editing === 'new') {
        return done(api.POST('/customers', { body: { code: form.code, name: form.name, email: form.email || null, phone: form.phone || null, payment_terms_days: terms, credit_limit: form.limit || null } }))
      }
      const id = (editing as Customer).id
      return done(api.PATCH('/customers/{id}', { params: { path: { id } }, body: {
        name: form.name, email: form.email, phone: form.phone, payment_terms_days: terms,
        credit_limit: form.limit || null, clear_credit_limit: form.limit === '',
      } }))
    },
    onSuccess: () => { toast.success(`${form.name} saved`); setEditing(null); return refresh() },
  })
  const toggle = useMutation({
    mutationFn: (c: Customer) => done(api.PATCH('/customers/{id}', { params: { path: { id: c.id } }, body: { active: !c.active } })),
    onSuccess: (_, c) => { toast.success(`${c.name} ${c.active ? 'deactivated' : 'activated'}`); return refresh() },
    onError: (e) => toast.error(e.message),
  })

  const EXPORT_MAX = 5000
  const exportAll = async () => {
    const rows = await allPages<Customer>((o) => ok(api.GET('/customers', { params: { query: { q: q || undefined, active, limit: 200, offset: o } } })), EXPORT_MAX)
    return { rows, truncated: rows.length >= EXPORT_MAX && (customers.data?.total ?? 0) > EXPORT_MAX }
  }
  const columns = useMemo<GridColumn<Customer>[]>(() => [
    { id: 'code', header: 'Code', kind: 'mono', value: (c) => c.code },
    { id: 'name', header: 'Name', value: (c) => c.name },
    { id: 'email', header: 'Email', value: (c) => c.email },
    { id: 'phone', header: 'Phone', value: (c) => c.phone },
    { id: 'terms', header: 'Payment terms', kind: 'number', value: (c) => `${c.payment_terms_days} days` },
    { id: 'limit', header: 'Credit limit', kind: 'amount', value: (c) => (c.credit_limit == null ? 'No limit' : formatMoney(c.credit_limit)) },
    { id: 'status', header: 'Status', value: (c) => (c.active ? 'Active' : 'Inactive'), render: (c) => <ActiveBadge active={c.active} /> },
    ...(partners.data ? [{ id: 'connection', header: 'Atlas connection', value: (c: Customer) => linkOf(partners.data, 'customer', c.id)?.status ?? 'none',
      render: (c: Customer) => <ConnectionBadge link={linkOf(partners.data, 'customer', c.id)} /> } satisfies GridColumn<Customer>] : []),
    ...(canWrite ? [{ id: 'actions', header: 'Actions', value: () => '', render: (c: Customer) => (
      <span className="flex gap-2">
        <Button size="sm" variant="outline" onClick={() => openDialog(c)}>Edit</Button>
        <Button size="sm" variant="outline" disabled={toggle.isPending} onClick={() => toggle.mutate(c)}>{c.active ? 'Deactivate' : 'Activate'}</Button>
        {c.active && <InviteButton kind="customer" party={c} link={linkOf(partners.data, 'customer', c.id)} />}
      </span>) } satisfies GridColumn<Customer>] : []),
    // eslint-disable-next-line react-hooks/exhaustive-deps
  ], [canWrite, toggle, partners.data])

  const tabs = [{ value: '', label: 'All' }, { value: 'active', label: 'Active' }, { value: 'inactive', label: 'Inactive' }]
  return (
    <div className="space-y-6">
      <PageHeader title="Customers" description="Who you sell to, with payment terms and an optional credit limit that sales orders are checked against."
        actions={canWrite && <Button onClick={() => openDialog('new')}>Add customer</Button>} />
      <GuidePanel topic={guide} onUseExample={canWrite ? () => { save.reset(); setForm({ ...blank, code: 'CUS-001', name: 'Globex Ltd', terms: '30', limit: '50000.00' }); setEditing('new') } : undefined} />
      <DataGrid cards caption="Customers" columns={columns} exportAll={exportAll} rows={customers.data?.items} getRowId={(c) => c.id} loading={customers.isFetching} error={customers.error} onRetry={() => customers.refetch()}
        page={customers.data && { offset, limit, total: customers.data.total }} onPageChange={setOffset} onLimitChange={reset(setLimit)}
        tabs={<StatusTabs label="Customer status" tabs={tabs} value={tab} onChange={reset(setTab)} />}
        empty={<EmptyState title={q || tab ? 'No customers match' : 'No customers yet'} hint={q || tab ? 'Try a different search or tab.' : canWrite ? 'A customer is who you sell to, with payment terms and an optional credit limit. Add the first one before quoting or selling.' : undefined} action={!q && !tab && canWrite ? <Button variant="outline" onClick={() => openDialog('new')}>Add the first customer</Button> : undefined} />}
        toolbar={<SearchField label="Search customers" placeholder="Search code, name or email" value={q} onSearch={reset(setQ)} />} />
      <FormDialog title={editing === 'new' ? 'Add customer' : 'Edit customer'} open={editing !== null} onOpenChange={(o) => !o && setEditing(null)} onSubmit={() => save.mutate()}
        pending={save.isPending} error={save.error} submitLabel={editing === 'new' ? 'Add customer' : 'Save'}>
        <div className="grid gap-4 sm:grid-cols-2">
          <Field label="Code" htmlFor="c-code" hint={editing === 'new' ? 'Short and unique, such as ACME' : 'The code cannot be changed'}>
            <Input id="c-code" value={form.code} onChange={set('code')} maxLength={20} required disabled={editing !== 'new'} />
          </Field>
          <Field label="Name" htmlFor="c-name"><Input id="c-name" value={form.name} onChange={set('name')} maxLength={200} required /></Field>
          <Field label="Email" htmlFor="c-email"><Input id="c-email" type="email" value={form.email} onChange={set('email')} /></Field>
          <Field label="Phone" htmlFor="c-phone"><Input id="c-phone" value={form.phone} onChange={set('phone')} maxLength={30} /></Field>
          <Field label="Payment terms (days)" htmlFor="c-terms" hint="Days after invoicing that payment is due"><Input id="c-terms" type="number" min={0} max={365} value={form.terms} onChange={set('terms')} required /></Field>
          <Field label="Credit limit" htmlFor="c-limit" hint="Empty for no limit; 0 for no credit"><Input id="c-limit" inputMode="decimal" pattern="[0-9]+(\.[0-9]{1,2})?" value={form.limit} onChange={set('limit')} /></Field>
        </div>
      </FormDialog>
    </div>
  )
}
