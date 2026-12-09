import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { EmptyState, PageHeader } from '@/components/page'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { useCompany } from '../CompanyPicker'

type Row = components['schemas']['TrialBalanceRow']

const COLUMNS: GridColumn<Row>[] = [
  { id: 'code', header: 'Code', kind: 'mono', value: (r) => r.code },
  { id: 'name', header: 'Account', value: (r) => r.name },
  { id: 'type', header: 'Type', value: (r) => r.account_type },
  { id: 'currency', header: 'Currency', kind: 'mono', value: (r) => r.currency },
  { id: 'debit', header: 'Debit', kind: 'number', value: (r) => r.debit },
  { id: 'credit', header: 'Credit', kind: 'number', value: (r) => r.credit },
]

const year = new Date().getFullYear()

export default function TrialBalance() {
  const { companyId, picker } = useCompany()
  const [from, setFrom] = useState(`${year}-01-01`)
  const [to, setTo] = useState(`${year}-12-31`)
  const q = useQuery({
    queryKey: ['trial-balance', companyId, from, to], enabled: !!companyId && !!from && !!to,
    queryFn: () => ok(api.GET('/trial-balance', { params: { query: { company_id: companyId, from, to } } })),
  })
  return (
    <div className="space-y-6">
      <PageHeader title="Trial balance" description="Posted lines added up per account for entries dated in the range. Opening balances from earlier dates are not carried in." actions={picker} />
      <div className="flex flex-wrap items-end gap-4">
        <div className="space-y-1.5"><Label htmlFor="tb-from">From</Label><Input id="tb-from" type="date" value={from} onChange={(e) => setFrom(e.target.value)} /></div>
        <div className="space-y-1.5"><Label htmlFor="tb-to">To</Label><Input id="tb-to" type="date" value={to} onChange={(e) => setTo(e.target.value)} /></div>
      </div>
      <DataGrid caption="Trial balance" columns={COLUMNS} rows={q.data?.rows} getRowId={(r) => `${r.account_id}-${r.currency}`} loading={q.isFetching} error={q.error} onRetry={() => q.refetch()}
        columnPicker={false} empty={<EmptyState title="Nothing posted in this range" hint="Only posted entries count; drafts do not." />} />
      {q.data && q.data.totals.length > 0 && (
        <ul aria-label="Totals" className="space-y-1 text-sm">
          {q.data.totals.map((t) => (
            <li key={t.currency}><span className="font-mono">{t.currency}</span> total: debit <span className="tabular-nums font-semibold">{t.debit}</span>, credit <span className="tabular-nums font-semibold">{t.credit}</span></li>
          ))}
        </ul>
      )}
    </div>
  )
}
