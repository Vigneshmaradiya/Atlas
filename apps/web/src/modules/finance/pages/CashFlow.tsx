import { useQuery } from '@tanstack/react-query'
import { CheckCircle2, Download, TriangleAlert } from 'lucide-react'
import { useState } from 'react'
import { Link } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { OptionSelect, DateField } from '@/components/controls'
import { FilterBar, FilterField } from '@/components/filter-bar'
import { ErrorState, MessageStrip, PageHeader, Section } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { download, toCsv } from '@/lib/csv'
import { useCompany } from '../CompanyPicker'
import { compareRange, longDate, Num, plain, StatementTable, type StatementAccount } from '../statement'

const year = new Date().getFullYear()
const COMPARE = [{ value: 'none', label: 'No comparison' }, { value: 'previous', label: 'Previous period' }, { value: 'year', label: 'Same dates last year' }]

/** Where the cash of a period came from, by the indirect method, from posted entries in the company's base currency (ADR 0061). */
export default function CashFlow() {
  const { companyId, picker, companies } = useCompany()
  const [from, setFrom] = useState(`${year}-01-01`)
  const [to, setTo] = useState(`${year}-12-31`)
  const [compare, setCompare] = useState('none')
  const cmp = compareRange(compare, from, to)
  const bad = !!from && !!to && to < from
  const q = useQuery({
    queryKey: ['cash-flow', companyId, from, to, cmp],
    enabled: !!companyId && !!from && !!to && !bad,
    queryFn: () => ok(api.GET('/cash-flow', { params: { query: { company_id: companyId, from, to, compare_from: cmp?.[0], compare_to: cmp?.[1] } } })),
  })
  const r = q.data
  const company = companies.data?.find((c) => c.id === companyId)?.name ?? ''
  const drill = (a: StatementAccount) => `/account-lines?company=${companyId}&account=${a.account_id}&from=${from}&to=${to}`
  const zero = (f: { amount: string; compare?: string | null }) => Number(f.amount) === 0 && Number(f.compare ?? 0) === 0
  const empty = !!r && r.accounts.every((a) => zero(a.figure)) && zero(r.net_result) && zero(r.opening_cash) && zero(r.closing_cash)
  const balanced = !!r && zero(r.difference)
  const exportCsv = () => {
    if (!r) return
    const f = (x: { amount: string; compare?: string | null }) => [x.amount, ...(cmp ? [x.compare] : [])]
    download(`cash-flow-${from}-${to}.csv`, toCsv(['Code', 'Line', 'Type', from + ' to ' + to, ...(cmp ? [`${cmp[0]} to ${cmp[1]}`] : [])], [
      ['', 'Net result', '', ...f(r.net_result)],
      ...r.accounts.filter((a) => a.postable && !zero(a.figure)).map((a) => [a.code, a.name, a.account_type, ...f(a.figure)]),
      ['', 'Net cash from operating activities', '', ...f(r.operating)], ['', 'Net cash from financing activities', '', ...f(r.financing)],
      ['', 'Net movement in cash', '', ...f(r.net_movement)], ['', 'Opening cash', '', ...f(r.opening_cash)], ['', 'Closing cash', '', ...f(r.closing_cash)],
      ['', 'Opening cash plus net movement less closing cash', '', ...f(r.difference)]]))
  }
  const line = (label: string, fig: { amount: string; compare?: string | null }, strong = false) => (
    <tr key={label} className={strong ? 'border-t border-border bg-muted/60' : 'border-t border-border/60'}>
      <th scope="row" className={`px-3 py-2 text-left ${strong ? 'font-semibold' : 'font-normal'}`}>{label}</th>
      <td className="px-3 py-2 text-right whitespace-nowrap"><Num value={fig.amount} currency={r!.currency} bold={strong} /></td>
      {cmp && <td className="px-3 py-2 text-right whitespace-nowrap"><Num value={fig.compare} currency={r!.currency} bold={strong} /></td>}
      {cmp && <td />}
    </tr>
  )
  return (
    <div className="space-y-6">
      <PageHeader title="Cash flow" description="Where the cash of the period came from and went, from the net result and the movement of the other accounts, from posted entries only."
        actions={<Button variant="outline" onClick={exportCsv} disabled={!r || empty}><Download aria-hidden />Export CSV</Button>} />
      <FilterBar label="Report filters">
        {picker && <FilterField label="Company" width="w-64">{picker}</FilterField>}
        <FilterField label="From" width="w-44"><DateField value={from} onChange={setFrom} /></FilterField>
        <FilterField label="To" width="w-44"><DateField value={to} onChange={setTo} /></FilterField>
        <FilterField label="Compare with" width="w-60"><OptionSelect label="Compare with" value={compare} onChange={setCompare} options={COMPARE} /></FilterField>
      </FilterBar>
      {bad && <MessageStrip tone="warning">The end date is before the start date.</MessageStrip>}
      {q.error && /Finance settings/.test(String((q.error as Error).message)) &&
        <MessageStrip tone="warning">Cash is the bank account chosen in Finance settings, and none is chosen yet. <Link className="underline underline-offset-4" to="/finance-settings">Open Finance settings</Link></MessageStrip>}
      {q.error && !/Finance settings/.test(String((q.error as Error).message)) && <ErrorState error={q.error} onRetry={() => q.refetch()} />}
      {!r && !q.error && !bad && <Skeleton className="h-64 w-full rounded-card" />}
      {r && (
        <Section title={`${company ? company + ' · ' : ''}Cash flow in ${r.currency}`}
          description={`${longDate(from)} to ${longDate(to)}${cmp ? `, compared with ${longDate(cmp[0])} to ${longDate(cmp[1])}` : ''}. Cash: ${r.cash_account}. Basis: posted entries. Generated ${new Date(r.generated_at).toLocaleString('en-IN')}.`}>
          {r.excluded_entries > 0 && <MessageStrip tone="warning">{r.excluded_entries} posted {r.excluded_entries === 1 ? 'entry is' : 'entries are'} in a currency other than {r.currency} and not included.</MessageStrip>}
          <StatementTable accounts={r.accounts} currency={r.currency} hasCompare={!!cmp} empty={empty} drill={drill}
            columns={['This period', 'Comparison']}
            sections={[
              { type: 'none', title: 'Operating: net result', total: r.net_result },
              { type: 'asset', title: 'Operating: change in assets', total: r.assets },
              { type: 'liability', title: 'Operating: change in liabilities', total: r.liabilities },
              { type: 'equity', title: 'Financing: change in equity', total: r.financing },
            ]}
            footer={<>
              {line('Net cash from operating activities', r.operating, true)}
              {line('Net cash from financing activities', r.financing, true)}
              {line('Net movement in cash', r.net_movement, true)}
              {line('Opening cash', r.opening_cash)}
              {line('Closing cash', r.closing_cash, true)}
              <tr className="border-t-2 border-border bg-muted"><th scope="row" className="px-3 py-3 text-left font-semibold">
                <span className="inline-flex items-center gap-2">{balanced ? <CheckCircle2 className="size-4 text-success" aria-hidden /> : <TriangleAlert className="size-4 text-destructive" aria-hidden />}
                  Check: {balanced ? 'opening cash plus net movement equals closing cash' : 'opening cash plus net movement does not equal closing cash'}</span></th>
                <td className="px-3 py-3 text-right font-semibold tabular-nums">{plain(r.difference.amount, r.currency)}</td>
                {cmp && <td className="px-3 py-3 text-right font-semibold tabular-nums">{plain(r.difference.compare, r.currency)}</td>}
                {cmp && <td />}</tr>
            </>} />
        </Section>
      )}
    </div>
  )
}
