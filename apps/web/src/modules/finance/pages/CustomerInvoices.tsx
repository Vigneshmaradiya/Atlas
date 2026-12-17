import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { Link } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { EmptyState, PageHeader, StatusBadge } from '@/components/page'
import { StatusTabs } from '@/components/status-tabs'
import { Button } from '@/components/ui/button'
import { useMe } from '@/shell/me'
import { useCompany } from '../CompanyPicker'

type Row = components['schemas']['CustomerInvoiceHeader']

const COLUMNS: GridColumn<Row>[] = [
  { id: 'number', header: 'Number', kind: 'mono', value: (r) => r.number, render: (r) => <Link className="font-medium underline-offset-4 hover:underline" to={`/customer-invoices/${r.id}`}>{r.number}</Link> },
  { id: 'customer', header: 'Customer', value: (r) => r.customer_name },
  { id: 'so', header: 'Sales order', kind: 'mono', value: (r) => r.sales_order_number },
  { id: 'date', header: 'Invoice date', kind: 'date', value: (r) => r.invoice_date },
  { id: 'due', header: 'Due', kind: 'date', value: (r) => r.due_date },
  { id: 'total', header: 'Total', kind: 'amount', value: (r) => `${r.total} ${r.currency}` },
  { id: 'base_total', header: 'In base currency', kind: 'money', value: (r) => r.base_total, currency: (r) => r.base_currency },
  { id: 'open', header: 'Open', kind: 'amount', value: (r) => r.open },
  { id: 'status', header: 'Status', value: (r) => r.payment_status ?? r.status, render: (r) => <StatusBadge status={r.payment_status ?? r.status} /> },
]

/** Customer invoices created from what a sales order delivered. Someone other than the person who entered one posts it. */
export default function CustomerInvoices() {
  const { can } = useMe()
  const { companyId, picker } = useCompany()
  const [status, setStatus] = useState('')
  const [offset, setOffset] = useState(0)
  const [limit, setLimit] = useState(25)
  const list = useQuery({
    queryKey: ['customer-invoices', companyId, status, offset, limit], enabled: !!companyId, placeholderData: keepPreviousData,
    queryFn: () => ok(api.GET('/customer-invoices', { params: { query: { company_id: companyId, status: status || undefined, limit, offset } } })),
  })
  const tabs = [{ value: '', label: 'All' }, { value: 'draft', label: 'Draft' }, { value: 'posted', label: 'Posted' }, { value: 'void', label: 'Void' }]
  return (
    <div className="space-y-6">
      <PageHeader title="Customer invoices" description="Billed from the deliveries of a sales order, in full or in part. Posting writes the journal entry (receivable against revenue) and is done by someone other than the person who entered the invoice."
        actions={<>{picker}{can('customer_invoice.write') && <Button render={<Link to="/customer-invoices/new" />}>New invoice</Button>}</>} />
      <DataGrid cards caption="Customer invoices" columns={COLUMNS} rows={list.data?.items} getRowId={(r) => r.id} loading={list.isFetching} error={list.error} onRetry={() => list.refetch()}
        page={list.data && { offset, limit, total: list.data.total }} onPageChange={setOffset} onLimitChange={(l) => { setLimit(l); setOffset(0) }}
        empty={<EmptyState title="No customer invoices" hint="Deliver a sales order, then create an invoice from it." />}
        tabs={<StatusTabs label="Invoice status" tabs={tabs} value={status} onChange={(s) => { setStatus(s); setOffset(0) }} />} />
    </div>
  )
}
