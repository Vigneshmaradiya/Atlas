import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { EmptyState, PageHeader } from '@/components/page'
import { DateField } from '@/components/controls'
import { FilterBar, FilterField } from '@/components/filter-bar'
import { useCompany } from '../../finance/CompanyPicker'

type Rollup = components['schemas']['RollupRow']
type Row = components['schemas']['ReportRow']

const ROLLUP: GridColumn<Rollup>[] = [
  { id: 'code', header: 'Code', kind: 'mono', value: (r) => r.code },
  { id: 'name', header: 'Cost centre', value: (r) => r.name },
  { id: 'currency', header: 'Currency', kind: 'mono', value: (r) => r.currency },
  { id: 'od', header: 'Own debit', kind: 'amount', value: (r) => r.own_debit },
  { id: 'oc', header: 'Own credit', kind: 'amount', value: (r) => r.own_credit },
  { id: 'rd', header: 'Rolled-up debit', kind: 'amount', value: (r) => r.rolled_debit },
  { id: 'rc', header: 'Rolled-up credit', kind: 'amount', value: (r) => r.rolled_credit },
]
const DETAIL: GridColumn<Row>[] = [
  { id: 'cc', header: 'Cost centre', kind: 'mono', value: (r) => r.cost_centre_code },
  { id: 'code', header: 'Account', kind: 'mono', value: (r) => r.account_code },
  { id: 'name', header: 'Name', value: (r) => r.account_name },
  { id: 'currency', header: 'Currency', kind: 'mono', value: (r) => r.currency },
  { id: 'debit', header: 'Debit', kind: 'amount', value: (r) => r.debit },
  { id: 'credit', header: 'Credit', kind: 'amount', value: (r) => r.credit },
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
      <PageHeader title="Cost centre report" description="Posted lines that carry a cost centre, for entries dated in the range. Rolled-up columns add every cost centre below. Lines without a cost centre are not shown." />
      <FilterBar label="Report filters">
        {picker && <FilterField label="Company" width="w-64">{picker}</FilterField>}
        <FilterField label="From" width="w-44"><DateField value={from} onChange={setFrom} /></FilterField>
        <FilterField label="To" width="w-44"><DateField value={to} onChange={setTo} /></FilterField>
      </FilterBar>
      <DataGrid caption="Totals per cost centre" columns={ROLLUP} rows={q.data?.rollup} getRowId={(r) => `${r.cost_centre_id}-${r.currency}`} loading={q.isFetching} error={q.error} onRetry={() => q.refetch()}
        columnPicker={false} empty={<EmptyState title="Nothing posted to a cost centre in this range" hint="Only posted entries count; drafts do not." />} />
      <DataGrid caption="Per cost centre and account" columns={DETAIL} rows={q.data?.rows} getRowId={(r) => `${r.cost_centre_id}-${r.account_id}-${r.currency}`} loading={q.isFetching} error={q.error} onRetry={() => q.refetch()}
        columnPicker={false} empty={<EmptyState title="No lines" />} />
    </div>
  )
}
