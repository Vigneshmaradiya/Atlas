import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { EmptyState, PageHeader, StatusBadge } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { formatDateTime } from '@/lib/format'
import { useMe } from '@/shell/me'
import { useCompany } from '../CompanyPicker'
import { GuidePanel } from '@/components/guide'
import { fiscalPeriods as guide } from '@/help/finance'

type Period = components['schemas']['Period']
const blank = { name: '', start: '', end: '' }

export default function Periods() {
  const qc = useQueryClient()
  const { can } = useMe()
  const { companyId, picker } = useCompany()
  const [open, setOpen] = useState(false)
  const [form, setForm] = useState(blank)
  const list = useQuery({
    queryKey: ['fiscal-periods', companyId], enabled: !!companyId,
    queryFn: () => ok(api.GET('/fiscal-periods', { params: { query: { company_id: companyId } } })),
  })
  const refresh = () => qc.invalidateQueries({ queryKey: ['fiscal-periods'] })
  const create = useMutation({
    mutationFn: () => ok(api.POST('/fiscal-periods', { body: { company_id: companyId, name: form.name, start_date: form.start, end_date: form.end } })),
    onSuccess: async () => { toast.success(`Period ${form.name} added`); setOpen(false); setForm(blank); await refresh() },
  })
  const act = useMutation({
    mutationFn: ({ id, action }: { id: string; action: 'close' | 'reopen' }) => ok(api.POST(`/fiscal-periods/{id}/${action}`, { params: { path: { id } } })),
    onSuccess: refresh,
    onError: (e) => toast.error(e.message),
  })
  const columns: GridColumn<Period>[] = [
    { id: 'name', header: 'Period', value: (p) => p.name },
    { id: 'start', header: 'From', kind: 'date', value: (p) => p.start_date },
    { id: 'end', header: 'To', kind: 'date', value: (p) => p.end_date },
    { id: 'status', header: 'Status', value: (p) => p.status, render: (p) => <StatusBadge status={p.status} /> },
    { id: 'closed', header: 'Closed', value: (p) => (p.closed_at ? formatDateTime(p.closed_at) : '') },
    ...(can('period.close') || can('period.reopen') ? [{ id: 'actions', header: '', value: () => '',
      render: (p: Period) => p.status === 'open'
        ? can('period.close') && <Button size="sm" variant="outline" disabled={act.isPending} aria-label={`Close ${p.name}`} onClick={() => act.mutate({ id: p.id, action: 'close' })}>Close</Button>
        : can('period.reopen') && <Button size="sm" variant="ghost" disabled={act.isPending} aria-label={`Reopen ${p.name}`} onClick={() => act.mutate({ id: p.id, action: 'reopen' })}>Reopen</Button> } satisfies GridColumn<Period>] : []),
  ]
  return (
    <div className="space-y-6">
      <PageHeader title="Fiscal periods" description="Entries can only be posted into an open period that covers their date. Closing and reopening are recorded in the audit trail; reopening needs its own permission."
        actions={<>{picker}{can('period.close') && <Button disabled={!companyId} onClick={() => { create.reset(); setOpen(true) }}>New period</Button>}</>} />
      <GuidePanel topic={guide} onUseExample={can('period.close') && companyId ? () => { create.reset(); setForm({ name: '2026-03', start: '2026-03-01', end: '2026-03-31' }); setOpen(true) } : undefined} />
      <DataGrid cards caption="Fiscal periods" columns={columns} rows={list.data} getRowId={(p) => p.id} loading={list.isFetching} error={list.error} onRetry={() => list.refetch()}
        empty={<EmptyState title="No periods yet" hint="Add a period before posting any journal entry." />} />
      <FormDialog title="New fiscal period" description="Periods of one company cannot overlap." open={open} onOpenChange={setOpen} onSubmit={() => create.mutate()} pending={create.isPending} error={create.error} submitLabel="Add period">
        <Field label="Name" htmlFor="fp-name"><Input id="fp-name" required maxLength={100} placeholder="2026-01" value={form.name} onChange={(e) => setForm({ ...form, name: e.target.value })} /></Field>
        <Field label="From" htmlFor="fp-start"><Input id="fp-start" type="date" required value={form.start} onChange={(e) => setForm({ ...form, start: e.target.value })} /></Field>
        <Field label="To" htmlFor="fp-end"><Input id="fp-end" type="date" required value={form.end} onChange={(e) => setForm({ ...form, end: e.target.value })} /></Field>
      </FormDialog>
    </div>
  )
}
