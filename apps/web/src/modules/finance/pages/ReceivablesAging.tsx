import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { Link } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { EmptyState, PageHeader, Section } from '@/components/page'
import { DateField } from '@/components/controls'
import { FilterBar, FilterField } from '@/components/filter-bar'
import { useCompany } from '../CompanyPicker'

type Row = components['schemas']['ArAgingRow']
type Item = components['schemas']['ArOpenItem']

const ROWS: GridColumn<Row>[] = [
  { id: 'customer', header: 'Customer', value: (r) => r.customer_name },
  { id: 'currency', header: 'Currency', kind: 'mono', value: (r) => r.currency },
  { id: 'current', header: 'Current', kind: 'number', value: (r) => r.current },
  { id: 'd30', header: '1-30', kind: 'number', value: (r) => r.days_1_30 },
  { id: 'd60', header: '31-60', kind: 'number', value: (r) => r.days_31_60 },
  { id: 'd61', header: '61+', kind: 'number', value: (r) => r.days_61_plus },
  { id: 'total', header: 'Total', kind: 'number', value: (r) => r.total },
]

const ITEMS: GridColumn<Item>[] = [
  { id: 'number', header: 'Invoice', kind: 'mono', value: (i) => i.number, render: (i) => <Link className="underline-offset-4 hover:underline" to={`/customer-invoices/${i.invoice_id}`}>{i.number}</Link> },
  { id: 'customer', header: 'Customer', value: (i) => i.customer_name },
  { id: 'so', header: 'Sales order', kind: 'mono', value: (i) => i.sales_order_number },
  { id: 'due', header: 'Due', kind: 'date', value: (i) => i.due_date },
  { id: 'days', header: 'Days overdue', kind: 'number', value: (i) => i.days_overdue },
  { id: 'bucket', header: 'Bucket', value: (i) => i.bucket },
  { id: 'open', header: 'Open', kind: 'number', value: (i) => `${i.open} ${i.currency}` },
]

/** What customers owe, by how long it is past due. Posted invoices with an open balance only. */
export default function ReceivablesAging() {
  const { companyId, picker } = useCompany()
  const [asOf, setAsOf] = useState(() => new Date().toISOString().slice(0, 10))
  const q = useQuery({
    queryKey: ['ar-aging', companyId, asOf], enabled: !!companyId && !!asOf,
    queryFn: () => ok(api.GET('/ar/aging', { params: { query: { company_id: companyId, as_of: asOf } } })),
  })
  return (
    <div className="space-y-6">
      <PageHeader title="Receivables aging" description="Open customer invoices grouped by days past the due date: current (not yet due), 1-30, 31-60 and 61 or more. See one customer's account on the Customer statement page." />
      <FilterBar label="Report filters">
        {picker && <FilterField label="Company" width="w-64">{picker}</FilterField>}
        <FilterField label="As of" width="w-44"><DateField value={asOf} onChange={setAsOf} /></FilterField>
      </FilterBar>
      <DataGrid caption="Aging by customer" columns={ROWS} rows={q.data?.rows} getRowId={(r) => `${r.customer_id}-${r.currency}`} loading={q.isFetching} error={q.error} onRetry={() => q.refetch()}
        columnPicker={false} empty={<EmptyState title="Nothing is open" hint="Posted invoices that are not fully collected appear here." />} />
      <Section title="Open items">
        <DataGrid caption="Open items" columns={ITEMS} rows={q.data?.items} getRowId={(i) => i.invoice_id} loading={q.isFetching} columnPicker={false}
          empty={<EmptyState title="No open items" />} />
      </Section>
    </div>
  )
}
