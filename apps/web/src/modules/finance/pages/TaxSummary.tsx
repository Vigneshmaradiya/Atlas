import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { Link } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { EmptyState, MessageStrip, PageHeader, Section } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { useCompany } from '../CompanyPicker'

type Row = components['schemas']['TaxSummaryRow']
type Doc = components['schemas']['TaxDocumentRow']
const year = new Date().getFullYear()
const rowKey = (r: Row) => `${r.kind}:${r.tax_code_id ?? 'adhoc'}:${r.rate}`

/** Output tax, input tax and net payable per code for a date range, from posted invoices, with the documents behind each line. */
export default function TaxSummary() {
  const { companyId, picker } = useCompany()
  const [from, setFrom] = useState(`${year}-01-01`)
  const [to, setTo] = useState(`${year}-12-31`)
  const [drill, setDrill] = useState<Row | null>(null)
  const q = useQuery({
    queryKey: ['tax-summary', companyId, from, to], enabled: !!companyId && !!from && !!to,
    queryFn: () => ok(api.GET('/tax/summary', { params: { query: { company_id: companyId, from, to } } })),
  })
  const docs = useQuery({
    queryKey: ['tax-summary-docs', companyId, from, to, drill && rowKey(drill)], enabled: !!drill && !!companyId,
    queryFn: () => ok(api.GET('/tax/summary/documents', { params: { query: { company_id: companyId, from, to, tax_code_id: drill?.tax_code_id ?? undefined, adhoc: drill?.tax_code_id ? undefined : true } } })),
  })
  const columns: GridColumn<Row>[] = [
    { id: 'kind', header: 'Kind', value: (r) => r.kind },
    { id: 'code', header: 'Code', kind: 'mono', value: (r) => r.code },
    { id: 'rate', header: 'Rate %', kind: 'number', value: (r) => r.rate },
    { id: 'base', header: 'Base', kind: 'number', value: (r) => r.base },
    { id: 'tax', header: 'Tax', kind: 'number', value: (r) => r.tax },
    { id: 'docs', header: '', value: () => '', render: (r) => <Button type="button" size="sm" variant="outline" onClick={() => setDrill(r)}>Documents</Button> },
  ]
  const docColumns: GridColumn<Doc>[] = [
    { id: 'number', header: 'Document', kind: 'mono', value: (d) => d.number, render: (d) => <Link className="underline" to={`/${d.doc_type === 'customer_invoice' ? 'customer-invoices' : 'supplier-invoices'}/${d.doc_id}`}>{d.number}</Link> },
    { id: 'type', header: 'Type', value: (d) => d.doc_type.replace('_', ' ') },
    { id: 'date', header: 'Counted on', kind: 'date', value: (d) => d.date },
    { id: 'sign', header: '', value: (d) => (d.sign < 0 ? 'reversal' : '') },
    { id: 'base', header: 'Base', kind: 'number', value: (d) => d.base },
    { id: 'tax', header: 'Tax', kind: 'number', value: (d) => d.tax },
  ]
  return (
    <div className="space-y-6">
      <PageHeader title="Tax summary" description="Tax charged on posted customer invoices (output) and supplier invoices (input) whose posting entry is dated in the range. A voided or cancelled invoice also counts negatively on the date of its reversal." actions={picker} />
      <MessageStrip tone="warning">This is a summary of what was booked, not a tax return. Atlas makes no compliance claim for any country.</MessageStrip>
      <div className="flex flex-wrap items-end gap-4">
        <div className="space-y-1.5"><Label htmlFor="ts-from">From</Label><Input id="ts-from" type="date" value={from} onChange={(e) => setFrom(e.target.value)} /></div>
        <div className="space-y-1.5"><Label htmlFor="ts-to">To</Label><Input id="ts-to" type="date" value={to} onChange={(e) => setTo(e.target.value)} /></div>
      </div>
      <DataGrid caption="Tax summary" columns={columns} rows={q.data?.rows} getRowId={rowKey} loading={q.isFetching} error={q.error} onRetry={() => q.refetch()} columnPicker={false}
        empty={<EmptyState title="No tax booked in this range" hint="Only coded or ad-hoc tax on posted invoices counts." />} />
      {q.data && (
        <ul aria-label="Totals" className="space-y-1 text-sm">
          <li>Output tax <span className="tabular-nums font-semibold">{q.data.output_tax}</span></li>
          <li>Input tax <span className="tabular-nums font-semibold">{q.data.input_tax}</span></li>
          <li>Net payable <span className="tabular-nums font-semibold">{q.data.net_payable}</span> <span className="text-muted-foreground">(negative means recoverable)</span></li>
        </ul>
      )}
      {drill && (
        <Section title={`Documents for ${drill.code} (${drill.kind})`} actions={<Button type="button" size="sm" variant="ghost" onClick={() => setDrill(null)}>Close</Button>}>
          <DataGrid caption="Documents" columns={docColumns} rows={docs.data} getRowId={(d) => `${d.doc_id}:${d.sign}`} loading={docs.isFetching} error={docs.error} onRetry={() => docs.refetch()} columnPicker={false}
            empty={<EmptyState title="No documents" />} />
        </Section>
      )}
    </div>
  )
}
