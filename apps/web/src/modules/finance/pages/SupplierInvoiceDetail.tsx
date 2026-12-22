import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { Link, useParams } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { ApprovalTimeline } from '@/components/approval-timeline'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { ErrorState, Section, StatusBadge } from '@/components/page'
import { RecordHeader } from '@/components/record'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Skeleton } from '@/components/ui/skeleton'
import { formatDate, formatDateTime, formatMoney } from '@/lib/format'
import { useMe } from '@/shell/me'
import { PrintButton, PrintSheet } from '@/components/print'
import { useDocumentSigners } from '@/lib/signers'
import { fxFacts, SetRate } from '@/components/doc-rate'

type Line = components['schemas']['InvoiceLine']
type MatchLine = components['schemas']['MatchLine']

const LINES: GridColumn<Line>[] = [
  { id: 'no', header: '#', kind: 'number', value: (l) => l.line_no },
  { id: 'po', header: 'Order line', kind: 'number', value: (l) => l.po_line_no },
  { id: 'qty', header: 'Quantity', kind: 'number', value: (l) => l.quantity },
  { id: 'price', header: 'Unit price', kind: 'amount', value: (l) => l.unit_price },
  { id: 'total', header: 'Amount', kind: 'amount', value: (l) => l.line_total },
  { id: 'tax', header: 'Tax', kind: 'amount', value: (l) => l.tax_amount },
]

type Tax = components['schemas']['LineTaxRow']
const TAXES: GridColumn<Tax>[] = [
  { id: 'line', header: 'Line', kind: 'number', value: (t) => t.line_no },
  { id: 'code', header: 'Code', kind: 'mono', value: (t) => t.code ?? 'Ad-hoc' },
  { id: 'rate', header: 'Rate %', kind: 'number', value: (t) => t.rate },
  { id: 'base', header: 'Base', kind: 'amount', value: (t) => t.base },
  { id: 'amount', header: 'Tax', kind: 'amount', value: (t) => t.amount },
]

const MATCH: GridColumn<MatchLine>[] = [
  { id: 'line', header: 'Line', kind: 'number', value: (l) => l.line_no },
  { id: 'ordered', header: 'Ordered', kind: 'number', value: (l) => l.ordered },
  { id: 'received', header: 'Received', kind: 'number', value: (l) => l.received },
  { id: 'prev', header: 'Invoiced before', kind: 'amount', value: (l) => l.previously_invoiced },
  { id: 'inv', header: 'Invoiced now', kind: 'amount', value: (l) => l.invoiced },
  { id: 'op', header: 'Ordered price', kind: 'amount', value: (l) => l.ordered_unit_price },
  { id: 'ip', header: 'Invoiced price', kind: 'amount', value: (l) => l.invoiced_unit_price },
  { id: 'result', header: 'Result', value: (l) => (l.issues.length ? l.issues.join('; ') : 'Matches') },
]

export default function SupplierInvoiceDetail() {
  const { id = '' } = useParams()
  const qc = useQueryClient()
  const { can } = useMe()
  const [reason, setReason] = useState('')
  const { signatures } = useDocumentSigners('supplier-invoice', id, [{ label: 'Checked by', action: 'prepared' }, { label: 'Approved by', action: 'posted' }])
  const q = useQuery({ queryKey: ['supplier-invoice', id], queryFn: () => ok(api.GET('/supplier-invoices/{id}', { params: { path: { id } } })) })
  const draft = q.data?.header.status === 'draft'
  const match = useQuery({ queryKey: ['supplier-invoice-match', id], enabled: draft, queryFn: () => ok(api.GET('/supplier-invoices/{id}/match', { params: { path: { id } } })) })
  const refresh = async () => { await qc.invalidateQueries({ queryKey: ['supplier-invoice', id] }); await qc.invalidateQueries({ queryKey: ['supplier-invoices'] }); await qc.invalidateQueries({ queryKey: ['supplier-invoice-match', id] }) }
  const post = useMutation({
    mutationFn: () => ok(api.POST('/supplier-invoices/{id}/post', { params: { path: { id } }, body: { override_reason: reason.trim() || null } })),
    onSuccess: refresh,
  })
  const cancel = useMutation({ mutationFn: () => ok(api.POST('/supplier-invoices/{id}/cancel', { params: { path: { id } }, body: {} })), onSuccess: refresh })
  if (q.isPending) return <div className="space-y-4" role="status" aria-label="Loading invoice"><Skeleton className="h-10 w-72" /><Skeleton className="h-64 w-full" /></div>
  if (q.error) return <ErrorState error={q.error} onRetry={() => q.refetch()} />
  const { header: h, lines } = q.data
  const mismatch = match.data && !match.data.matched
  const entry = (eid: string, label: string) => <Link className="underline-offset-4 hover:underline" to={`/journal-entries/${eid}`}>{label}</Link>

  return (
    <div className="space-y-6">
      <RecordHeader title={h.number} meta={<StatusBadge status={h.status} />}
        actions={<>
          <PrintButton label={`Supplier invoice ${h.number}`} />
          {draft && can('supplier_invoice.write') && <SetRate kind="supplier_invoice" id={id} current={h.exchange_rate} currency={h.currency} base={h.base_currency} queryKeys={[['supplier-invoice', id]]} />}
          {draft && can('supplier_invoice.post') && <Button disabled={post.isPending || (!!mismatch && !reason.trim())} onClick={() => post.mutate()}>Post</Button>}
          {h.status === 'posted' && can('supplier_invoice.post') && <Button variant="outline" disabled={cancel.isPending} onClick={() => cancel.mutate()}>Cancel invoice</Button>}
        </>}
        facts={[
          { label: 'Supplier', value: h.supplier_name },
          { label: 'Supplier invoice no.', value: h.supplier_invoice_number },
          { label: 'Order', value: <Link className="underline-offset-4 hover:underline" to={`/purchase-orders/${h.purchase_order_id}`}>{h.purchase_order_number}</Link> },
          { label: 'Invoice date', value: formatDate(h.invoice_date) },
          { label: 'Due', value: formatDate(h.due_date) },
          { label: 'Subtotal', value: formatMoney(h.subtotal, h.currency) },
          { label: 'Tax', value: formatMoney(h.tax_total, h.currency) },
          { label: 'Total', value: formatMoney(h.total, h.currency) },
          ...fxFacts(h),
          { label: 'Paid', value: formatMoney(h.paid, h.currency) },
          { label: 'Open', value: formatMoney(h.open, h.currency) },
          { label: 'Entered', value: formatDateTime(h.created_at) },
          ...(h.posted_at ? [{ label: 'Posted', value: formatDateTime(h.posted_at) }] : []),
          ...(h.journal_entry_id ? [{ label: 'Journal entry', value: entry(h.journal_entry_id, 'posting entry') }] : []),
          ...(h.cancel_entry_id ? [{ label: 'Cancelled by', value: entry(h.cancel_entry_id, 'reversing entry') }] : []),
        ]} />
      {(post.error || cancel.error) && <p role="alert" className="text-sm text-destructive">{(post.error ?? cancel.error)?.message}</p>}
      <ApprovalTimeline docType="supplier_invoice" id={id} actions={draft && can('supplier_invoice.post')} />
      {h.match_override_reason && <p className="rounded-card bg-muted px-5 py-3 text-sm"><span className="text-muted-foreground">Match overridden: </span>{h.match_override_reason}</p>}
      <Section title="Lines" description={`${lines.length} lines`}>
        <DataGrid caption="Invoice lines" columns={LINES} rows={lines} getRowId={(l) => String(l.line_no)} columnPicker={false} />
      </Section>
      {q.data.taxes.length > 0 && (
        <Section title="Tax by code" description="What each line was taxed with when the invoice was entered. Coded tax is debited to its input tax account when posted.">
          <DataGrid caption="Tax by code" columns={TAXES} rows={q.data.taxes} getRowId={(t) => `${t.line_no}:${t.code ?? 'adhoc'}`} columnPicker={false} />
        </Section>
      )}
      <PrintSheet docType="supplier_invoice" title="Supplier invoice" number={h.number} date={h.invoice_date}
        parties={[{ label: 'Supplier', lines: [h.supplier_name, `Their invoice no. ${h.supplier_invoice_number}`] }, { label: 'Order', lines: [h.purchase_order_number] }]}
        facts={[['Due', h.due_date], ['Currency', h.currency], ['Status', h.status]]}
        columns={[{ header: '#' }, { header: 'Order line' }, { header: 'Quantity', align: 'right' }, { header: 'Unit price', align: 'right' }, { header: 'Amount', align: 'right' }, { header: 'Tax', align: 'right' }]}
        rows={lines.map((l) => [l.line_no, l.po_line_no, l.quantity, l.unit_price, l.line_total, l.tax_amount])}
        totals={[['Subtotal', h.subtotal], ['Tax', h.tax_total], [`Total ${h.currency}`, h.total]]}
        notes={h.match_override_reason ? `Match overridden: ${h.match_override_reason}` : null} signatures={signatures} />
      {draft && match.data && (
        <Section title="Three-way match"
 description={`Ordered, received and invoiced. Tolerance ${match.data.tolerance_percent}%. ${match.data.matched ? 'The invoice matches.' : 'The invoice does not match.'}`}>
          <DataGrid caption="Three-way match" columns={MATCH} rows={match.data.lines} getRowId={(l) => String(l.line_no)} columnPicker={false} />
          {mismatch && can('supplier_invoice.override_match') && can('supplier_invoice.post') && (
            <div className="mt-3 max-w-xl space-y-1.5">
              <Label htmlFor="si-reason">Override reason</Label>
              <Input id="si-reason" maxLength={500} value={reason} onChange={(e) => setReason(e.target.value)} placeholder="Why this invoice is posted despite the mismatch" />
            </div>
          )}
          {mismatch && !can('supplier_invoice.override_match') && <p className="mt-3 text-sm text-muted-foreground">Posting is blocked. Ask someone allowed to override a failed match.</p>}
        </Section>
      )}
    </div>
  )
}
