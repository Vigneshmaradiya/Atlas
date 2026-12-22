import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { formatAmount } from '@/lib/format'
import { Link } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { OptionSelect } from '@/components/controls'
import { FilterBar, FilterField } from '@/components/filter-bar'
import { EmptyState, PageHeader, Section } from '@/components/page'
import { ProductCell } from '@/components/cells'

type Row = components['schemas']['ValuationRow']
type Recon = components['schemas']['Reconciliation']

const COLUMNS: GridColumn<Row>[] = [
  { id: 'company', header: 'Company', value: (r) => r.company_name },
  { id: 'warehouse', header: 'Warehouse', value: (r) => r.warehouse_code },
  { id: 'product', header: 'Product', value: (r) => r.product_name, render: (r) => <ProductCell name={r.product_name} sku={r.sku} /> },
  { id: 'qty', header: 'Quantity', kind: 'number', value: (r) => `${r.quantity} ${r.unit_code}` },
  { id: 'avg', header: 'Average cost', kind: 'amount', value: (r) => r.average_cost },
  { id: 'value', header: 'Value', kind: 'amount', value: (r) => r.value },
]

const RECON: GridColumn<Recon>[] = [
  { id: 'company', header: 'Company', value: (r) => r.company_name },
  { id: 'account', header: 'Inventory account', value: (r) => `${r.account_code} ${r.account_name}` },
  { id: 'ledger', header: 'Ledger balance', kind: 'amount', value: (r) => r.ledger_balance },
  { id: 'stock', header: 'Stock value', kind: 'amount', value: (r) => r.stock_value },
  { id: 'diff', header: 'Difference', kind: 'amount', value: (r) => r.difference, render: (r) => <span className={Number(r.difference) !== 0 ? 'font-medium text-destructive' : ''}>{formatAmount(r.difference)}</span> },
]

/** Stock value (moving average) per warehouse and product, with a reconciliation against the inventory account. ADR 0018. */
export default function StockValuation() {
  const [company, setCompany] = useState('all')
  const companies = useQuery({ queryKey: ['companies'], queryFn: () => ok(api.GET('/companies')) })
  const report = useQuery({
    queryKey: ['stock', 'valuation', company],
    queryFn: () => ok(api.GET('/stock-valuation', { params: { query: { company_id: company === 'all' ? undefined : company } } })),
  })
  const picker = (companies.data?.length ?? 0) > 1
    ? <OptionSelect label="Company" value={company} onChange={setCompany} options={[{ value: 'all', label: 'All companies' }, ...(companies.data ?? []).map((c) => ({ value: c.id, label: c.name }))]} />
    : null
  return (
    <div className="space-y-6">
      <PageHeader title="Stock valuation"
        description="What the stock on hand is worth at moving-average cost. Receipts add value at the order price, issues take it out at the current average. Stock that existed before valuation started counts at zero." />
      {picker && <FilterBar label="Report filters"><FilterField label="Company" width="w-64">{picker}</FilterField></FilterBar>}
      <Section title="Reconciliation" description="The inventory account named by the goods receipt rule, against stock value. A difference means stock predates posting, opening stock was imported without a journal, or only some events post.">
        <DataGrid caption="Inventory account against stock value" columns={RECON} rows={report.data?.reconciliation} getRowId={(r) => r.company_id} loading={report.isFetching} error={report.error} onRetry={() => report.refetch()} columnPicker={false}
          empty={<EmptyState title="Posting is not set up" hint={<span>Choose the accounts under <Link className="underline" to="/finance-settings">Finance settings</Link> to post stock to the ledger.</span>} />} />
      </Section>
      <Section title="Value by warehouse and product" description={report.data ? `Total value ${formatAmount(report.data.total_value)}` : undefined}>
        <DataGrid caption="Stock value" columns={COLUMNS} rows={report.data?.rows} getRowId={(r) => `${r.warehouse_id}-${r.product_id}`} loading={report.isFetching} error={report.error} onRetry={() => report.refetch()}
          exportAll={async () => ({ rows: report.data?.rows ?? [] })}
          empty={<EmptyState title="No stock yet" hint="Receive goods into a warehouse to see its value." />} />
      </Section>
    </div>
  )
}
