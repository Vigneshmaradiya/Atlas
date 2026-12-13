import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { allPages } from '@/api/all-pages'
import type { components } from '@/api/schema'
import { OptionSelect } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { EmptyState, PageHeader } from '@/components/page'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { useCompany } from '../CompanyPicker'
import { PrintButton, PrintSheet } from '@/components/print'
import { CurrencySelect } from '@/components/currency-select'
import { useBaseCurrency } from '@/lib/currencies'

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
      <div className="flex flex-wrap items-end gap-4">
        <OptionSelect label="Customer" className="w-64" value={customerId} onChange={setPicked} options={options} />
        <div className="space-y-1.5"><Label htmlFor="st-cur">Currency</Label><CurrencySelect id="st-cur" label="Currency" className="w-72" base={base} value={ccy} onChange={setCurrency} /></div>
        <div className="space-y-1.5"><Label htmlFor="st-from">From</Label><Input id="st-from" type="date" className="w-44" value={from} onChange={(e) => setFrom(e.target.value)} /></div>
        <div className="space-y-1.5"><Label htmlFor="st-to">To</Label><Input id="st-to" type="date" className="w-44" value={to} onChange={(e) => setTo(e.target.value)} /></div>
      </div>
      {q.data && <p className="text-sm">Opening balance <span className="font-semibold tabular-nums">{q.data.opening_balance}</span>, closing balance <span className="font-semibold tabular-nums">{q.data.closing_balance}</span> {q.data.currency}</p>}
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
