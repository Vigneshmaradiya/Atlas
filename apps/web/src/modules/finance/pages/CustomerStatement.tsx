import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { allPages } from '@/api/all-pages'
import type { components } from '@/api/schema'
import { DateField, OptionSelect } from '@/components/controls'
import { FilterBar, FilterField } from '@/components/filter-bar'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { EmptyState, PageHeader } from '@/components/page'
import { useCompany } from '../CompanyPicker'
import { PrintButton, PrintSheet } from '@/components/print'
import { CurrencySelect } from '@/components/currency-select'
import { useBaseCurrency } from '@/lib/currencies'
import { KpiTile } from '@/components/kpi'

type Row = components['schemas']['ArStatementRow']

const COLUMNS: GridColumn<Row>[] = [
  { id: 'date', header: 'Date', kind: 'date', value: (r) => r.date },
  { id: 'kind', header: 'Type', value: (r) => r.kind },
  { id: 'number', header: 'Document', kind: 'mono', value: (r) => r.number },
  { id: 'ref', header: 'Reference', value: (r) => r.reference ?? '' },
  { id: 'amount', header: 'Amount', kind: 'number', value: (r) => r.amount },
  { id: 'balance', header: 'Balance owed', kind: 'number', value: (r) => r.balance },
]

const today = () => new Date().toISOString().slice(0, 10)

/** A customer's account for one currency: what they owed at the start, then invoices, voids and receipts with a running balance. */
export default function CustomerStatement() {
  const { companyId, picker } = useCompany()
  const customers = useQuery({ queryKey: ['customers', 'options'], queryFn: () => allPages((o) => ok(api.GET('/customers', { params: { query: { limit: 200, offset: o } } }))) })
  const options = (customers.data ?? []).map((c) => ({ value: c.id, label: `${c.code} ${c.name}` }))
  const [picked, setPicked] = useState('')
  const customerId = picked || options[0]?.value || ''
  const [currency, setCurrency] = useState('')
  const [from, setFrom] = useState(() => `${new Date().getFullYear()}-01-01`)
  const [to, setTo] = useState(today)
  const base = useBaseCurrency(companyId)
  const ccy = currency || base || ''
  const valid = /^[A-Z]{3}$/.test(ccy) && from <= to
  const customerName = options.find((o) => o.value === customerId)?.label ?? ''
  const q = useQuery({
    queryKey: ['customer-statement', customerId, companyId, ccy, from, to], enabled: !!customerId && !!companyId && valid,
    queryFn: () => ok(api.GET('/customers/{id}/statement', { params: { path: { id: customerId }, query: { company_id: companyId, currency: ccy, from, to } } })),
  })
  return (
    <div className="space-y-6">
      <PageHeader title="Customer statement" description="Posted invoices add to what the customer owes; receipts and voids take it off. One currency at a time." actions={<>{picker}{q.data && <PrintButton label={`Statement ${customerName}`} />}</>} />
      <FilterBar label="Statement filters">
        <FilterField label="Customer" width="w-72"><OptionSelect label="Customer" value={customerId} onChange={setPicked} options={options} /></FilterField>
        <FilterField label="Currency" width="w-80"><CurrencySelect label="Currency" base={base} value={ccy} onChange={setCurrency} /></FilterField>
        <FilterField label="From" width="w-48"><DateField value={from} onChange={setFrom} /></FilterField>
        <FilterField label="To" width="w-48"><DateField value={to} onChange={setTo} /></FilterField>
      </FilterBar>
      {q.data && (
        <div className="grid gap-4 sm:grid-cols-2">
          <KpiTile label={`Opening balance (${q.data.currency})`} value={q.data.opening_balance} />
          <KpiTile label={`Closing balance (${q.data.currency})`} value={q.data.closing_balance} tone="blue" />
        </div>
      )}
      <DataGrid caption="Customer statement" columns={COLUMNS} rows={q.data?.lines} getRowId={(r) => `${r.kind}-${r.document_id}`} loading={q.isFetching} error={q.error} onRetry={() => q.refetch()}
        columnPicker={false} empty={<EmptyState title="No activity in this range" />} />
      {q.data && (
        <PrintSheet docType="customer_statement" title="Statement of account" date={`${from} to ${to}`}
          parties={[{ label: 'Customer', lines: [customerName] }]}
          facts={[['Currency', q.data.currency], ['Opening balance', q.data.opening_balance], ['Closing balance', q.data.closing_balance]]}
          columns={[{ header: 'Date' }, { header: 'Type' }, { header: 'Document' }, { header: 'Reference' }, { header: 'Amount', align: 'right' }, { header: 'Balance owed', align: 'right' }]}
          rows={q.data.lines.map((r) => [r.date, r.kind, r.number, r.reference, r.amount, r.balance])}
          totals={[[`Closing balance ${q.data.currency}`, q.data.closing_balance]]} />
      )}
    </div>
  )
}
