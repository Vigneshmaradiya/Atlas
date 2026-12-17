import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { Link, useSearchParams } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DateField, OptionSelect } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { FilterBar, FilterField } from '@/components/filter-bar'
import { EmptyState, MessageStrip, PageHeader } from '@/components/page'
import { useCompany } from '../CompanyPicker'
import { Num } from '../statement'

const year = new Date().getFullYear()
type Line = components['schemas']['AccountLine']

/** Every posted line of one account in a date range with a running balance: where a statement number comes from. Reached from Profit and loss and Balance sheet. */
export default function AccountLines() {
  const [sp, setSp] = useSearchParams()
  const { companyId: first, picker } = useCompany()
  const companyId = sp.get('company') ?? first
  const cc = sp.get('cc') ?? ''
  const [account, setAccount] = useState(sp.get('account') ?? '')
  const [from, setFrom] = useState(sp.get('from') ?? `${year}-01-01`)
  const [to, setTo] = useState(sp.get('to') ?? `${year}-12-31`)
  const accounts = useQuery({ queryKey: ['accounts', companyId], enabled: !!companyId, queryFn: () => ok(api.GET('/accounts', { params: { query: { company_id: companyId } } })) })
  const q = useQuery({
    queryKey: ['account-lines', companyId, account, from, to, cc], enabled: !!companyId && !!account && !!from && !!to && to >= from,
    queryFn: () => ok(api.GET('/account-lines', { params: { query: { company_id: companyId, account_id: account, from, to, cost_centre_id: cc || undefined } } })),
  })
  const cur = q.data?.currency ?? 'INR'
  const set = (k: string, v: string, f: (s: string) => void) => { f(v); setSp((p) => { const n = new URLSearchParams(p); n.set(k, v); return n }, { replace: true }) }
  const columns: GridColumn<Line>[] = [
    { id: 'date', header: 'Date', kind: 'date', value: (l) => l.entry_date },
    { id: 'entry', header: 'Entry', kind: 'mono', value: (l) => l.entry_number, render: (l) => <Link className="underline-offset-4 hover:underline" to={`/journal-entries/${l.entry_id}`}>{l.entry_number}</Link> },
    { id: 'text', header: 'Text', value: (l) => l.description ?? l.memo ?? '' },
    { id: 'debit', header: 'Debit', kind: 'amount', value: (l) => l.debit, render: (l) => (Number(l.debit) ? <Num value={l.debit} currency={cur} /> : '') },
    { id: 'credit', header: 'Credit', kind: 'amount', value: (l) => l.credit, render: (l) => (Number(l.credit) ? <Num value={l.credit} currency={cur} /> : '') },
    { id: 'balance', header: 'Balance', kind: 'amount', value: (l) => l.balance, render: (l) => <Num value={l.balance} currency={cur} /> },
  ]
  const opts = (accounts.data ?? []).filter((a) => a.postable).map((a) => ({ value: a.id, label: `${a.code} ${a.name}` }))
  return (
    <div className="space-y-6">
      <PageHeader title="Account lines" description="Posted lines of one account with a running balance (debits less credits, in parentheses when credit). Opening balance is everything posted before the start date." />
      <FilterBar label="Account line filters">
        {picker && <FilterField label="Company" width="w-64">{picker}</FilterField>}
        <FilterField label="Account" width="w-72"><OptionSelect label="Account" value={account} onChange={(v) => set('account', v, setAccount)} options={opts} /></FilterField>
        <FilterField label="From" width="w-44"><DateField value={from} onChange={(v) => set('from', v, setFrom)} /></FilterField>
        <FilterField label="To" width="w-44"><DateField value={to} onChange={(v) => set('to', v, setTo)} /></FilterField>
      </FilterBar>
      {!account && <EmptyState title="Choose an account" hint="Or open it from a line of Profit and loss or Balance sheet." />}
      {cc && <MessageStrip tone="info">Only lines booked on one cost centre, from Budget vs actual. <Link className="underline underline-offset-4" to={`/account-lines?company=${companyId}&account=${account}&from=${from}&to=${to}`}>Show all lines</Link></MessageStrip>}
      {to < from && <MessageStrip tone="warning">The end date is before the start date.</MessageStrip>}
      {q.data && (
        <>
          <p className="text-sm"><span className="font-mono">{q.data.account_code}</span> {q.data.account_name} in {q.data.currency}. Opening balance <Num value={q.data.opening} currency={cur} bold />.</p>
          {q.data.truncated && <MessageStrip tone="warning">Only the first 2000 lines are shown; narrow the dates.</MessageStrip>}
          <DataGrid caption="Account lines" columns={columns} rows={q.data.lines} getRowId={(l) => `${l.entry_id}-${l.line_no}`} loading={q.isFetching} error={q.error} onRetry={() => q.refetch()}
            columnPicker={false} empty={<EmptyState title="No posted entries in this period" hint={<Link className="underline underline-offset-4" to="/journal-entries">Journal entries</Link>} />} />
        </>
      )}
    </div>
  )
}
