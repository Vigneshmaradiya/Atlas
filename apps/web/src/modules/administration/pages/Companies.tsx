import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useMemo, useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok, done } from '@/api/call'
import type { components } from '@/api/schema'
import { SearchField } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { EmptyState, PageHeader, StatusBadge } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { useMe } from '@/shell/me'
import { GuidePanel } from '@/components/guide'
import { companies as guide } from '@/help/organisation'

type Company = components['schemas']['Company']
type FiscalYear = components['schemas']['FiscalYear']
const blankYear = { company: '', label: '', start: '', end: '' }

export default function Companies() {
  const qc = useQueryClient()
  const { can } = useMe()
  const canWrite = can('company.write')
  const [q, setQ] = useState('')
  const [open, setOpen] = useState(false)
  const [name, setName] = useState('')
  const companies = useQuery({ queryKey: ['companies'], queryFn: () => ok(api.GET('/companies')) })
  const create = useMutation({
    mutationFn: () => done(api.POST('/companies', { body: { name } })),
    onSuccess: () => { toast.success(`${name} added`); setOpen(false); setName(''); return qc.invalidateQueries({ queryKey: ['companies'] }) },
  })
  // Fiscal years (ADR 0056): posting needs an open year, and legal document numbers restart in each one.
  const canYear = can('period.close')
  const canReopen = can('period.reopen')
  const [yearOpen, setYearOpen] = useState(false)
  const [yf, setYf] = useState(blankYear)
  const years = useQuery({ queryKey: ['fiscal-years'], queryFn: () => ok(api.GET('/fiscal-years', { params: { query: {} } })) })
  const refreshYears = () => qc.invalidateQueries({ queryKey: ['fiscal-years'] })
  const addYear = useMutation({
    mutationFn: () => ok(api.POST('/fiscal-years', { body: { company_id: yf.company, label: yf.label || null, start_date: yf.start || null, end_date: yf.end || null } })),
    onSuccess: async (y) => { toast.success(`Fiscal year ${y.label} added`); setYearOpen(false); setYf(blankYear); await refreshYears() },
  })
  const yearAct = useMutation({
    mutationFn: ({ id, action }: { id: string; action: 'close' | 'reopen' }) => ok(api.POST(`/fiscal-years/{id}/${action}`, { params: { path: { id } } })),
    onSuccess: refreshYears,
    onError: (e) => toast.error(e.message),
  })
  const companyName = (id: string) => companies.data?.find((c) => c.id === id)?.name ?? id
  const yearColumns: GridColumn<FiscalYear>[] = [
    { id: 'company', header: 'Company', value: (y) => companyName(y.company_id) },
    { id: 'label', header: 'Year', value: (y) => y.label, render: (y) => <span className="font-medium">{y.label}</span> },
    { id: 'start', header: 'From', kind: 'date', value: (y) => y.start_date },
    { id: 'end', header: 'To', kind: 'date', value: (y) => y.end_date },
    { id: 'periods', header: 'Open periods', value: (y) => `${y.open_periods} of ${y.periods}` },
    { id: 'status', header: 'Status', value: (y) => y.status, render: (y) => <StatusBadge status={y.status} /> },
    ...(canYear || canReopen ? [{ id: 'actions', header: '', value: () => '',
      render: (y: FiscalYear) => y.status === 'open'
        ? canYear && <Button size="sm" variant="outline" disabled={yearAct.isPending} aria-label={`Close fiscal year ${y.label}`} onClick={() => yearAct.mutate({ id: y.id, action: 'close' })}>Close</Button>
        : canReopen && <Button size="sm" variant="ghost" disabled={yearAct.isPending} aria-label={`Reopen fiscal year ${y.label}`} onClick={() => yearAct.mutate({ id: y.id, action: 'reopen' })}>Reopen</Button> } satisfies GridColumn<FiscalYear>] : []),
  ]
  const columns = useMemo<GridColumn<Company>[]>(() => [
    { id: 'name', header: 'Company', sortable: true, value: (c) => c.name, render: (c) => <span className="font-medium">{c.name}</span> },
    { id: 'id', header: 'Id', kind: 'mono', value: (c) => c.id, defaultHidden: true },
  ], [])
  const shown = companies.data?.filter((c) => c.name.toLowerCase().includes(q.trim().toLowerCase()))
  return (
    <div className="space-y-6">
      <PageHeader title="Companies" description="The legal entities in your organisation. Orders, numbering and warehouses belong to a company."
        actions={canWrite && <Button onClick={() => { create.reset(); setOpen(true) }}>Add company</Button>} />
      <GuidePanel topic={guide} onUseExample={canYear ? () => { addYear.reset(); setYf({ ...blankYear, company: companies.data?.[0]?.id ?? '', label: '2027' }); setYearOpen(true) } : undefined} />
      <DataGrid caption="Companies" columns={columns} rows={shown} getRowId={(c) => c.id} loading={companies.isFetching} error={companies.error} onRetry={() => companies.refetch()}
        empty={<EmptyState title="No companies yet" hint={canWrite ? 'Add your first legal entity.' : undefined} />}
        toolbar={<SearchField label="Search companies" placeholder="Search company name" value={q} onSearch={setQ} />} />
      <div className="space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 className="text-base font-semibold">Fiscal years</h2>
            <p className="text-sm text-muted-foreground">Documents can only be posted into an open fiscal year. Invoices, credit notes, journal entries, receipts and payments are numbered without gaps per company and fiscal year, e.g. CI-2026-000001. A year closes only when all its periods are closed.</p>
          </div>
          {canYear && <Button variant="outline" onClick={() => { addYear.reset(); setYf({ ...blankYear, company: companies.data?.[0]?.id ?? '' }); setYearOpen(true) }}>New fiscal year</Button>}
        </div>
        <DataGrid caption="Fiscal years" columns={yearColumns} rows={years.data?.years} getRowId={(y) => y.id} loading={years.isFetching} error={years.error} onRetry={() => years.refetch()}
          empty={<EmptyState title="No fiscal years yet" hint="Add a period, or a fiscal year here, before posting." />} />
        {years.data?.warnings.map((w) => <p key={w} className="text-sm text-amber-700">{w}</p>)}
      </div>
      <FormDialog title="New fiscal year" description="Leave the dates empty to follow on from the company's latest year (one year long)." open={yearOpen} onOpenChange={setYearOpen} onSubmit={() => addYear.mutate()} pending={addYear.isPending} error={addYear.error} submitLabel="Add fiscal year">
        <Field label="Company" htmlFor="fy-company">
          <select id="fy-company" required className="h-9 w-full rounded-md border bg-background px-3 text-sm" value={yf.company} onChange={(e) => setYf({ ...yf, company: e.target.value })}>
            {companies.data?.map((c) => <option key={c.id} value={c.id}>{c.name}</option>)}
          </select>
        </Field>
        <Field label="Label" htmlFor="fy-label"><Input id="fy-label" maxLength={20} placeholder="2026 or 2026-27" value={yf.label} onChange={(e) => setYf({ ...yf, label: e.target.value })} /></Field>
        <Field label="From" htmlFor="fy-start"><Input id="fy-start" type="date" value={yf.start} onChange={(e) => setYf({ ...yf, start: e.target.value })} /></Field>
        <Field label="To" htmlFor="fy-end"><Input id="fy-end" type="date" value={yf.end} onChange={(e) => setYf({ ...yf, end: e.target.value })} /></Field>
      </FormDialog>
      <FormDialog title="Add company" open={open} onOpenChange={setOpen} onSubmit={() => create.mutate()} pending={create.isPending} error={create.error} submitLabel="Add company">
        <Field label="Legal name" htmlFor="c-name"><Input id="c-name" value={name} onChange={(e) => setName(e.target.value)} maxLength={200} required /></Field>
      </FormDialog>
    </div>
  )
}
