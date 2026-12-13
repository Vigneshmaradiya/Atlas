import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { EmptyState, PageHeader } from '@/components/page'
import { Input } from '@/components/ui/input'
import { FilterBar, FilterField } from '@/components/filter-bar'
import { useCompany } from '../../finance/CompanyPicker'

type Row = components['schemas']['VarianceRow']

const COLUMNS: GridColumn<Row>[] = [
  { id: 'cc', header: 'Cost centre', kind: 'mono', value: (r) => r.cost_centre_code },
  { id: 'code', header: 'Account', kind: 'mono', value: (r) => r.account_code },
  { id: 'name', header: 'Name', value: (r) => r.account_name },
  { id: 'currency', header: 'Currency', kind: 'mono', value: (r) => r.currency },
  { id: 'ver', header: 'Version', kind: 'number', value: (r) => String(r.version) },
  { id: 'budget', header: 'Budget', kind: 'number', value: (r) => r.budget },
  { id: 'actual', header: 'Actual', kind: 'number', value: (r) => r.actual },
  { id: 'variance', header: 'Variance', kind: 'number', value: (r) => r.variance },
]

export default function BudgetVariance() {
  const { companyId, picker } = useCompany()
  const [fiscalYear, setFiscalYear] = useState(() => String(new Date().getFullYear()))
  const q = useQuery({
    queryKey: ['budget-variance', companyId, fiscalYear], enabled: !!companyId && /^[0-9]{4}$/.test(fiscalYear),
    queryFn: () => ok(api.GET('/budget-variance', { params: { query: { company_id: companyId, fiscal_year: Number(fiscalYear) } } })),
  })
  return (
    <div className="space-y-6">
      <PageHeader title="Actual vs budget" description="The current budget version against posted lines for the cost centre, 1 January to 31 December. Variance is budget minus actual; a negative number is overspent. A header account budget covers the accounts below it." />
      <FilterBar label="Report filters">
        {picker && <FilterField label="Company" width="w-64">{picker}</FilterField>}
        <FilterField label="Fiscal year" width="w-40"><Input inputMode="numeric" pattern="[0-9]{4}" value={fiscalYear} onChange={(e) => setFiscalYear(e.target.value)} /></FilterField>
      </FilterBar>
      <DataGrid caption="Actual vs budget" columns={COLUMNS} rows={q.data} getRowId={(r) => `${r.budget_id}-${r.account_id}`} loading={q.isFetching} error={q.error} onRetry={() => q.refetch()}
        columnPicker={false} empty={<EmptyState title="No budgets for this year" hint="Add a budget first." />} />
    </div>
  )
}
