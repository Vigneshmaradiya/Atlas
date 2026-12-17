import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { Link } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DateField, OptionSelect } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { EmptyState, MessageStrip, PageHeader } from '@/components/page'
import { Input } from '@/components/ui/input'
import { FilterBar, FilterField } from '@/components/filter-bar'
import { cn } from '@/lib/utils'
import { Num } from '../../finance/statement'
import { useCompany } from '../../finance/CompanyPicker'

type Row = components['schemas']['VarianceRow']

/** Inverse trend (ADR 0061): these are costs, so spending over the plan is the bad direction. The word is shown too, never colour alone. */
const tone = (v: string) => (Number(v) < 0 ? 'text-destructive' : Number(v) > 0 ? 'text-success' : '')
const word = (v: string) => (Number(v) < 0 ? 'Over' : Number(v) > 0 ? 'Under' : 'On budget')

/** "12.50%"; a negative one in parentheses, like the amounts. */
const pct = (v: string) => (Number(v) < 0 ? `(${Math.abs(Number(v)).toFixed(2)}%)` : `${Number(v).toFixed(2)}%`)

/** The current budget version against posted lines for a period inside the year, per cost centre and account, with a drill-down to the lines. */
export default function BudgetVariance() {
  const { companyId, picker } = useCompany()
  const [fiscalYear, setFiscalYear] = useState(() => String(new Date().getFullYear()))
  const [from, setFrom] = useState(`${fiscalYear}-01-01`)
  const [to, setTo] = useState(`${fiscalYear}-12-31`)
  const [centre, setCentre] = useState('all')
  const yearOk = /^[0-9]{4}$/.test(fiscalYear)
  const inYear = yearOk && !!from && !!to && from.startsWith(fiscalYear) && to.startsWith(fiscalYear) && to >= from
  const onYear = (v: string) => { setFiscalYear(v); if (/^[0-9]{4}$/.test(v)) { setFrom(`${v}-01-01`); setTo(`${v}-12-31`) } }
  const centres = useQuery({
    queryKey: ['cost-centres', companyId], enabled: !!companyId,
    queryFn: () => ok(api.GET('/cost-centres', { params: { query: { company_id: companyId } } })),
  })
  const q = useQuery({
    queryKey: ['budget-variance', companyId, fiscalYear, from, to, centre], enabled: !!companyId && inYear,
    queryFn: () => ok(api.GET('/budget-variance', { params: { query: { company_id: companyId, fiscal_year: Number(fiscalYear), from, to, cost_centre_id: centre === 'all' ? undefined : centre } } })),
  })
  const columns: GridColumn<Row>[] = [
    { id: 'cc', header: 'Cost centre', kind: 'mono', value: (r) => r.cost_centre_code },
    { id: 'code', header: 'Account', kind: 'mono', value: (r) => r.account_code,
      render: (r) => <Link className="underline-offset-4 hover:underline" aria-label={`Lines of ${r.account_code} ${r.account_name} on ${r.cost_centre_code}`}
        to={`/account-lines?company=${companyId}&account=${r.account_id}&from=${from}&to=${to}&cc=${r.cost_centre_id}`}>{r.account_code}</Link> },
    { id: 'name', header: 'Name', value: (r) => r.account_name },
    { id: 'currency', header: 'Currency', kind: 'mono', value: (r) => r.currency },
    { id: 'budget', header: 'Budget', kind: 'amount', value: (r) => r.budget, render: (r) => <Num value={r.budget} currency={r.currency} /> },
    { id: 'actual', header: 'Actual', kind: 'amount', value: (r) => r.actual, render: (r) => <Num value={r.actual} currency={r.currency} /> },
    { id: 'variance', header: 'Variance', kind: 'amount', value: (r) => r.variance,
      render: (r) => <span className={cn('tabular-nums', tone(r.variance))}><Num value={r.variance} currency={r.currency} /></span> },
    { id: 'pct', header: 'Variance %', kind: 'amount', value: (r) => r.variance_pct,
      render: (r) => (r.variance_pct == null ? <span className="text-muted-foreground">No budget</span>
        : <span className={cn('tabular-nums', tone(r.variance))}>{pct(r.variance_pct)} <span className="text-xs">{word(r.variance)}</span></span>) },
  ]
  return (
    <div className="space-y-6">
      <PageHeader title="Budget vs actual" description="The current budget version against posted lines for a period. An annual amount counts a twelfth per month (a part month by its days). Variance is budget less actual; a negative number, in parentheses, is overspent. A header account budget covers the accounts below it." />
      <FilterBar label="Report filters">
        {picker && <FilterField label="Company" width="w-64">{picker}</FilterField>}
        <FilterField label="Fiscal year" width="w-32"><Input inputMode="numeric" pattern="[0-9]{4}" value={fiscalYear} onChange={(e) => onYear(e.target.value)} /></FilterField>
        <FilterField label="From" width="w-44"><DateField value={from} onChange={setFrom} /></FilterField>
        <FilterField label="To" width="w-44"><DateField value={to} onChange={setTo} /></FilterField>
        <FilterField label="Cost centre" width="w-56"><OptionSelect label="Cost centre" value={centre} onChange={setCentre}
          options={[{ value: 'all', label: 'All cost centres' }, ...(centres.data ?? []).map((c) => ({ value: c.id, label: `${c.code} ${c.name}` }))]} /></FilterField>
      </FilterBar>
      {!inYear && yearOk && <MessageStrip tone="warning">Choose dates inside {fiscalYear}, the end not before the start.</MessageStrip>}
      <p className="text-xs text-muted-foreground">Red and Over: spent more than planned. Green and Under: spent less. Percentages are of the period budget.</p>
      <DataGrid caption="Budget vs actual" columns={columns} rows={q.data} getRowId={(r) => `${r.budget_id}-${r.account_id}`} loading={q.isFetching} error={q.error} onRetry={() => q.refetch()}
        cards columnPicker={false} empty={<EmptyState title="No budgets for this year" hint="Add a budget first." />} />
    </div>
  )
}
