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

type Row = components['schemas']['InvoiceHeader']

const COLUMNS: GridColumn<Row>[] = [
  { id: 'number', header: 'Number', kind: 'mono', value: (r) => r.number, render: (r) => <Link className="font-medium underline-offset-4 hover:underline" to={`/supplier-invoices/${r.id}`}>{r.number}</Link> },
  { id: 'supplier', header: 'Supplier', value: (r) => r.supplier_name },
  { id: 'theirs', header: 'Supplier invoice no.', kind: 'mono', value: (r) => r.supplier_invoice_number },
  { id: 'po', header: 'Order', kind: 'mono', value: (r) => r.purchase_order_number },
  { id: 'due', header: 'Due', kind: 'date', value: (r) => r.due_date },
  { id: 'total', header: 'Total', kind: 'amount', value: (r) => `${r.total} ${r.currency}` },
  { id: 'base_total', header: 'In base currency', kind: 'money', value: (r) => r.base_total, currency: (r) => r.base_currency },
  { id: 'open', header: 'Open', kind: 'amount', value: (r) => r.open },
  { id: 'status', header: 'Status', value: (r) => r.status, render: (r) => <StatusBadge status={r.status} /> },
]

export default function SupplierInvoices() {
  const { can } = useMe()
  const { companyId, picker } = useCompany()
  const [status, setStatus] = useState('')
  const [offset, setOffset] = useState(0)
  const [limit, setLimit] = useState(25)
  const list = useQuery({
    queryKey: ['supplier-invoices', companyId, status, offset, limit], enabled: !!companyId, placeholderData: keepPreviousData,
    queryFn: () => ok(api.GET('/supplier-invoices', { params: { query: { company_id: companyId, status: status || undefined, limit, offset } } })),
  })
  const tabs = [{ value: '', label: 'All' }, { value: 'draft', label: 'Draft' }, { value: 'posted', label: 'Posted' }, { value: 'cancelled', label: 'Cancelled' }]
  return (
    <div className="space-y-6">
      <PageHeader title="Supplier invoices" description="Entered against an approved purchase order and checked against what was ordered and received. Someone other than the person who entered an invoice posts it."
        actions={<>{picker}{can('supplier_invoice.write') && <Button render={<Link to="/supplier-invoices/new" />}>New invoice</Button>}</>} />
      <DataGrid cards caption="Supplier invoices" columns={COLUMNS} rows={list.data?.items} getRowId={(r) => r.id} loading={list.isFetching} error={list.error} onRetry={() => list.refetch()}
        page={list.data && { offset, limit, total: list.data.total }} onPageChange={setOffset} onLimitChange={(l) => { setLimit(l); setOffset(0) }}
        empty={<EmptyState title="No supplier invoices" hint="Enter an invoice against an approved purchase order." />}
        tabs={<StatusTabs label="Invoice status" tabs={tabs} value={status} onChange={(s) => { setStatus(s); setOffset(0) }} />} />
    </div>
  )
}
