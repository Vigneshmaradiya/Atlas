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
import { EmptyState, PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { useMe } from '@/shell/me'
import { useCompany } from '../../finance/CompanyPicker'
import { CurrencySelect } from '@/components/currency-select'
import { EntityCell } from '@/components/cells'

type Header = components['schemas']['BudgetHeader']
const AMOUNT = '[0-9]+(\\.[0-9]{1,4})?'
const year = new Date().getFullYear()

/** Budgets are versioned: saving again for the same cost centre, year and currency adds the next version. */
export default function Budgets() {
  const qc = useQueryClient()
  const { can } = useMe()
  const canWrite = can('budget.write')
  const { companyId, picker } = useCompany()
  const [open, setOpen] = useState(false)
  const [costCentre, setCostCentre] = useState('')
  const [fiscalYear, setFiscalYear] = useState(String(year))
  const [currency, setCurrency] = useState('EUR')
  const [note, setNote] = useState('')
  const [lines, setLines] = useState([{ account_id: '', amount: '' }])
  const [shown, setShown] = useState<string | null>(null)

  const list = useQuery({
    queryKey: ['budgets', companyId], enabled: !!companyId,
    queryFn: () => ok(api.GET('/budgets', { params: { query: { company_id: companyId } } })),
  })
  const centres = useQuery({
    queryKey: ['cost-centres', companyId], enabled: !!companyId,
    queryFn: () => ok(api.GET('/cost-centres', { params: { query: { company_id: companyId } } })),
  })
  const accounts = useQuery({
    queryKey: ['accounts', companyId], enabled: !!companyId,
    queryFn: () => ok(api.GET('/accounts', { params: { query: { company_id: companyId } } })),
  })
  const detail = useQuery({
    queryKey: ['budget', shown], enabled: !!shown,
    queryFn: () => ok(api.GET('/budgets/{id}', { params: { path: { id: shown ?? '' } } })),
  })
  const centreOptions = (centres.data ?? []).filter((c) => c.active).map((c) => ({ value: c.id, label: `${c.code} ${c.name}` }))
  const accountOptions = (accounts.data ?? []).filter((a) => a.active && a.account_type === 'expense').map((a) => ({ value: a.id, label: `${a.code} ${a.name}` }))
  const save = useMutation({
    mutationFn: () => ok(api.POST('/budgets', { body: {
      company_id: companyId, cost_centre_id: costCentre || centreOptions[0]?.value || '', fiscal_year: Number(fiscalYear),
      currency: currency.toUpperCase(), note: note || null,
      lines: lines.map((l) => ({ account_id: l.account_id || accountOptions[0]?.value || '', amount: l.amount || '0' })),
    } })),
    onSuccess: async (b) => { toast.success(`Budget version ${b.header.version} saved`); setOpen(false); await qc.invalidateQueries({ queryKey: ['budgets'] }) },
  })

  const columns: GridColumn<Header>[] = [
    { id: 'year', header: 'Year', kind: 'number', value: (b) => String(b.fiscal_year) },
    { id: 'cc', header: 'Cost centre', kind: 'mono', value: (b) => b.cost_centre_code },
    { id: 'cur', header: 'Currency', kind: 'mono', value: (b) => b.currency },
    { id: 'ver', header: 'Version', kind: 'number', value: (b) => String(b.version) },
    { id: 'note', header: 'Note', value: (b) => b.note ?? '' },
    { id: 'open', header: '', value: () => '', render: (b) => <Button size="sm" variant="ghost" aria-label={`Show version ${b.version} for ${b.cost_centre_code} ${b.fiscal_year}`} onClick={() => setShown(b.id)}>Lines</Button> },
  ]

  return (
    <div className="space-y-6">
      <PageHeader title="Budgets" description="An annual amount per expense account for one cost centre. Saving again adds a new version; the highest version is the one the variance report uses. Earlier versions are kept."
        actions={<>{picker}{canWrite && <Button disabled={!companyId} onClick={() => { save.reset(); setOpen(true) }}>New budget version</Button>}</>} />
      <DataGrid caption="Budgets" columns={columns} rows={list.data} getRowId={(b) => b.id} loading={list.isFetching} error={list.error} onRetry={() => list.refetch()}
        empty={<EmptyState title="No budgets yet" hint="Add a cost centre first, then a budget for it." />} />
      {detail.data && (
        <section aria-label="Budget lines" className="space-y-1 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4 text-sm">
          <h2 className="text-base font-semibold">{detail.data.header.cost_centre_code} {detail.data.header.fiscal_year}, version {detail.data.header.version}</h2>
          <ul>{detail.data.lines.map((l) => <li key={l.account_id}><EntityCell codeFirst code={l.account_code} name={l.account_name} />: <span className="tabular-nums font-semibold">{l.amount}</span> {detail.data?.header.currency}</li>)}</ul>
        </section>
      )}
      <FormDialog title="New budget version" open={open} onOpenChange={setOpen} onSubmit={() => save.mutate()} pending={save.isPending} error={save.error} submitLabel="Save budget" disabled={centreOptions.length === 0 || accountOptions.length === 0}>
        <Field label="Cost centre"><OptionSelect label="Cost centre" className="w-full" value={costCentre || centreOptions[0]?.value || ''} onChange={setCostCentre} options={centreOptions} /></Field>
        <Field label="Fiscal year" htmlFor="bd-year"><Input id="bd-year" required inputMode="numeric" pattern="[0-9]{4}" value={fiscalYear} onChange={(e) => setFiscalYear(e.target.value)} /></Field>
        <Field label="Currency" htmlFor="bd-cur"><CurrencySelect id="bd-cur" label="Currency" value={currency} onChange={setCurrency} /></Field>
        <Field label="Note" htmlFor="bd-note"><Input id="bd-note" maxLength={200} value={note} onChange={(e) => setNote(e.target.value)} /></Field>
        {lines.map((l, i) => (
          <div key={i} className="grid grid-cols-[minmax(0,1fr)_8rem] gap-2">
            <OptionSelect label={`Account ${i + 1}`} className="w-full" value={l.account_id || accountOptions[0]?.value || ''} onChange={(v) => setLines((ls) => ls.map((x, j) => (j === i ? { ...x, account_id: v } : x)))} options={accountOptions} />
            <Input aria-label={`Amount ${i + 1}`} required placeholder="Amount" inputMode="decimal" pattern={AMOUNT} value={l.amount} onChange={(e) => setLines((ls) => ls.map((x, j) => (j === i ? { ...x, amount: e.target.value } : x)))} />
          </div>
        ))}
        <Button type="button" variant="outline" size="sm" onClick={() => setLines((ls) => [...ls, { account_id: '', amount: '' }])}>Add line</Button>
      </FormDialog>
    </div>
  )
}
