import { useQuery } from '@tanstack/react-query'
import { CheckCircle2, Download, TriangleAlert } from 'lucide-react'
import { useState } from 'react'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { DateField, OptionSelect } from '@/components/controls'
import { FilterBar, FilterField } from '@/components/filter-bar'
import { ErrorState, PageHeader, Section } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { download, toCsv } from '@/lib/csv'
import { useCompany } from '../CompanyPicker'
import { longDate, plain, shift, StatementTable, type StatementAccount } from '../statement'

const COMPARE = [{ value: 'none', label: 'No comparison' }, { value: 'month', label: 'One month earlier' }, { value: 'year', label: 'One year earlier' }]

/** Assets against liabilities and equity as of a date, from every posted entry up to it, with a check line (ADR 0059). */
export default function BalanceSheet() {
  const { companyId, picker, companies } = useCompany()
  const [asOf, setAsOf] = useState(new Date().toISOString().slice(0, 10))
  const [compare, setCompare] = useState('none')
  const cmp = !asOf ? undefined : compare === 'month' ? shift(asOf, 0, -1) : compare === 'year' ? shift(asOf, 0, 0, -1) : undefined
  const q = useQuery({
    queryKey: ['balance-sheet', companyId, asOf, cmp], enabled: !!companyId && !!asOf,
    queryFn: () => ok(api.GET('/balance-sheet', { params: { query: { company_id: companyId, as_of: asOf, compare_as_of: cmp } } })),
  })
  const r = q.data
  const company = companies.data?.find((c) => c.id === companyId)?.name ?? ''
  const drill = (a: StatementAccount) => `/account-lines?company=${companyId}&account=${a.account_id}&from=1900-01-01&to=${asOf}`
  const empty = !!r && r.accounts.every((a) => Number(a.figure.amount) === 0 && Number(a.figure.compare ?? 0) === 0) && Number(r.result_to_date.amount) === 0
  const balanced = !!r && Number(r.difference.amount) === 0 && Number(r.difference.compare ?? 0) === 0
  const exportCsv = () => {
    if (!r) return
    download(`balance-sheet-${asOf}.csv`, toCsv(['Code', 'Account', 'Type', asOf, ...(cmp ? [cmp] : [])], [
      ...r.accounts.filter((a) => a.postable && (Number(a.figure.amount) !== 0 || Number(a.figure.compare ?? 0) !== 0)).map((a) => [a.code, a.name, a.account_type, a.figure.amount, ...(cmp ? [a.figure.compare] : [])]),
      ['', 'Result to date', 'equity', r.result_to_date.amount, ...(cmp ? [r.result_to_date.compare] : [])],
      ['', 'Assets less liabilities and equity', '', r.difference.amount, ...(cmp ? [r.difference.compare] : [])]]))
  }
  return (
    <div className="space-y-6">
      <PageHeader title="Balance sheet" description="What the company owns and owes as of a date, from every posted entry up to it, in the company's base currency."
        actions={<Button variant="outline" onClick={exportCsv} disabled={!r || empty}><Download aria-hidden />Export CSV</Button>} />
      <FilterBar label="Report filters">
        {picker && <FilterField label="Company" width="w-64">{picker}</FilterField>}
        <FilterField label="As of" width="w-44"><DateField value={asOf} onChange={setAsOf} /></FilterField>
        <FilterField label="Compare with" width="w-60"><OptionSelect label="Compare with" value={compare} onChange={setCompare} options={COMPARE} /></FilterField>
      </FilterBar>
      {q.error && <ErrorState error={q.error} onRetry={() => q.refetch()} />}
      {!r && !q.error && <Skeleton className="h-64 w-full rounded-card" />}
      {r && (
        <Section title={`${company ? company + ' · ' : ''}Balance sheet in ${r.currency}`}
          description={`As of ${longDate(asOf)}${cmp ? `, compared with ${longDate(cmp)}` : ''}. Basis: posted entries up to that date. Generated ${new Date(r.generated_at).toLocaleString('en-IN')}.`}>
          {r.excluded_entries > 0 && <p role="status" className="text-sm text-warning">{r.excluded_entries} posted {r.excluded_entries === 1 ? 'entry is' : 'entries are'} in a currency other than {r.currency} and not included.</p>}
          <StatementTable accounts={r.accounts} currency={r.currency} hasCompare={!!cmp} empty={empty} drill={drill}
            columns={['As of', 'Comparison']}
            sections={[
              { type: 'asset', title: 'Assets', total: r.assets },
              { type: 'liability', title: 'Liabilities', total: r.liabilities },
              { type: 'equity', title: 'Equity', total: r.equity, extra: [{ label: 'Result to date (revenue less expenses, all posted entries)', figure: r.result_to_date }] },
            ]}
            footer={<tr className="border-t-2 border-border bg-muted"><th scope="row" className="px-3 py-3 text-left font-semibold">
              <span className="inline-flex items-center gap-2">{balanced ? <CheckCircle2 className="size-4 text-success" aria-hidden /> : <TriangleAlert className="size-4 text-destructive" aria-hidden />}
                Check: assets less liabilities and equity, {balanced ? 'balanced' : 'does not balance'}</span></th>
              <td className="px-3 py-3 text-right font-semibold tabular-nums">{plain(r.difference.amount, r.currency)}</td>
              {cmp && <td className="px-3 py-3 text-right font-semibold tabular-nums">{plain(r.difference.compare, r.currency)}</td>}
              {cmp && <td />}</tr>} />
        </Section>
      )}
    </div>
  )
}
