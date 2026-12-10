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
import { useCompany } from '../../finance/CompanyPicker'

type Rollup = components['schemas']['RollupRow']
type Row = components['schemas']['ReportRow']

const ROLLUP: GridColumn<Rollup>[] = [
  { id: 'code', header: 'Code', kind: 'mono', value: (r) => r.code },
  { id: 'name', header: 'Cost centre', value: (r) => r.name },
  { id: 'currency', header: 'Currency', kind: 'mono', value: (r) => r.currency },
  { id: 'od', header: 'Own debit', kind: 'number', value: (r) => r.own_debit },
  { id: 'oc', header: 'Own credit', kind: 'number', value: (r) => r.own_credit },
  { id: 'rd', header: 'Rolled-up debit', kind: 'number', value: (r) => r.rolled_debit },
  { id: 'rc', header: 'Rolled-up credit', kind: 'number', value: (r) => r.rolled_credit },
]
const DETAIL: GridColumn<Row>[] = [
  { id: 'cc', header: 'Cost centre', kind: 'mono', value: (r) => r.cost_centre_code },
  { id: 'code', header: 'Account', kind: 'mono', value: (r) => r.account_code },
  { id: 'name', header: 'Name', value: (r) => r.account_name },
  { id: 'currency', header: 'Currency', kind: 'mono', value: (r) => r.currency },
  { id: 'debit', header: 'Debit', kind: 'number', value: (r) => r.debit },
  { id: 'credit', header: 'Credit', kind: 'number', value: (r) => r.credit },
]
const year = new Date().getFullYear()

export default function CostCentreReport() {
  const { companyId, picker } = useCompany()
  const [from, setFrom] = useState(`${year}-01-01`)
  const [to, setTo] = useState(`${year}-12-31`)
  const q = useQuery({
    queryKey: ['cost-centre-report', companyId, from, to], enabled: !!companyId && !!from && !!to,
    queryFn: () => ok(api.GET('/cost-centre-report', { params: { query: { company_id: companyId, from, to } } })),
  })
  return (
    <div className="space-y-6">
      <PageHeader title="Cost centre report" description="Posted lines that carry a cost centre, for entries dated in the range. Rolled-up columns add every cost centre below. Lines without a cost centre are not shown." actions={picker} />
      <div className="flex flex-wrap items-end gap-4">
        <div className="space-y-1.5"><Label htmlFor="cr-from">From</Label><Input id="cr-from" type="date" value={from} onChange={(e) => setFrom(e.target.value)} /></div>
        <div className="space-y-1.5"><Label htmlFor="cr-to">To</Label><Input id="cr-to" type="date" value={to} onChange={(e) => setTo(e.target.value)} /></div>
      </div>
      <DataGrid caption="Totals per cost centre" columns={ROLLUP} rows={q.data?.rollup} getRowId={(r) => `${r.cost_centre_id}-${r.currency}`} loading={q.isFetching} error={q.error} onRetry={() => q.refetch()}
        columnPicker={false} empty={<EmptyState title="Nothing posted to a cost centre in this range" hint="Only posted entries count; drafts do not." />} />
      <DataGrid caption="Per cost centre and account" columns={DETAIL} rows={q.data?.rows} getRowId={(r) => `${r.cost_centre_id}-${r.account_id}-${r.currency}`} loading={q.isFetching} error={q.error} onRetry={() => q.refetch()}
        columnPicker={false} empty={<EmptyState title="No lines" />} />
    </div>
  )
}
