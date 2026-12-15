import { useQuery } from '@tanstack/react-query'
import { Download } from 'lucide-react'
import { useState } from 'react'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { OptionSelect, DateField } from '@/components/controls'
import { FilterBar, FilterField } from '@/components/filter-bar'
import { ErrorState, MessageStrip, PageHeader, Section } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { download, toCsv } from '@/lib/csv'
import { useCompany } from '../CompanyPicker'
import { compareRange, longDate, plain, StatementTable, type StatementAccount } from '../statement'

const year = new Date().getFullYear()
const COMPARE = [{ value: 'none', label: 'No comparison' }, { value: 'previous', label: 'Previous period' }, { value: 'year', label: 'Same dates last year' }]

/** Revenue less expenses for a period, from posted entries in the company's base currency (ADR 0059). */
export default function ProfitLoss() {
  const { companyId, picker, companies } = useCompany()
  const [from, setFrom] = useState(`${year}-01-01`)
  const [to, setTo] = useState(`${year}-12-31`)
  const [compare, setCompare] = useState('none')
  const cmp = compareRange(compare, from, to)
  const bad = !!from && !!to && to < from
  const q = useQuery({
    queryKey: ['profit-loss', companyId, from, to, cmp],
    enabled: !!companyId && !!from && !!to && !bad,
    queryFn: () => ok(api.GET('/profit-loss', { params: { query: { company_id: companyId, from, to, compare_from: cmp?.[0], compare_to: cmp?.[1] } } })),
  })
  const r = q.data
  const company = companies.data?.find((c) => c.id === companyId)?.name ?? ''
  const drill = (a: StatementAccount) => `/account-lines?company=${companyId}&account=${a.account_id}&from=${from}&to=${to}`
  const empty = !!r && r.accounts.every((a) => Number(a.figure.amount) === 0 && Number(a.figure.compare ?? 0) === 0)
  const exportCsv = () => {
    if (!r) return
    download(`profit-and-loss-${from}-${to}.csv`, toCsv(['Code', 'Account', 'Type', from + ' to ' + to, ...(cmp ? [`${cmp[0]} to ${cmp[1]}`] : [])],
      [...r.accounts.filter((a) => a.postable && (Number(a.figure.amount) !== 0 || Number(a.figure.compare ?? 0) !== 0)).map((a) => [a.code, a.name, a.account_type, a.figure.amount, ...(cmp ? [a.figure.compare] : [])]),
        ['', 'Net result', '', r.net_result.amount, ...(cmp ? [r.net_result.compare] : [])]]))
  }
  return (
    <div className="space-y-6">
      <PageHeader title="Profit and loss" description="Revenue less expenses for the period, from posted entries only, in the company's base currency."
        actions={<Button variant="outline" onClick={exportCsv} disabled={!r || empty}><Download aria-hidden />Export CSV</Button>} />
      <FilterBar label="Report filters">
        {picker && <FilterField label="Company" width="w-64">{picker}</FilterField>}
        <FilterField label="From" width="w-44"><DateField value={from} onChange={setFrom} /></FilterField>
        <FilterField label="To" width="w-44"><DateField value={to} onChange={setTo} /></FilterField>
        <FilterField label="Compare with" width="w-60"><OptionSelect label="Compare with" value={compare} onChange={setCompare} options={COMPARE} /></FilterField>
      </FilterBar>
      {bad && <MessageStrip tone="warning">The end date is before the start date.</MessageStrip>}
      {q.error && <ErrorState error={q.error} onRetry={() => q.refetch()} />}
      {!r && !q.error && !bad && <Skeleton className="h-64 w-full rounded-card" />}
      {r && (
        <Section title={`${company ? company + ' · ' : ''}Profit and loss in ${r.currency}`}
          description={`${longDate(from)} to ${longDate(to)}${cmp ? `, compared with ${longDate(cmp[0])} to ${longDate(cmp[1])}` : ''}. Basis: posted entries. Generated ${new Date(r.generated_at).toLocaleString('en-IN')}.`}>
          {r.excluded_entries > 0 && <MessageStrip tone="warning">{r.excluded_entries} posted {r.excluded_entries === 1 ? 'entry is' : 'entries are'} in a currency other than {r.currency} and not included.</MessageStrip>}
          <StatementTable accounts={r.accounts} currency={r.currency} hasCompare={!!cmp} empty={empty} drill={drill}
            columns={['This period', 'Comparison']}
            sections={[{ type: 'income', title: 'Revenue', total: r.revenue }, { type: 'expense', title: 'Expenses', total: r.expenses }]}
            footer={<tr className="border-t-2 border-border bg-muted"><th scope="row" className="px-3 py-3 text-left font-semibold">Net result</th>
              <td className="px-3 py-3 text-right font-semibold tabular-nums">{plain(r.net_result.amount, r.currency)}</td>
              {cmp && <td className="px-3 py-3 text-right font-semibold tabular-nums">{plain(r.net_result.compare, r.currency)}</td>}
              {cmp && <td />}</tr>} />
        </Section>
      )}
    </div>
  )
}
