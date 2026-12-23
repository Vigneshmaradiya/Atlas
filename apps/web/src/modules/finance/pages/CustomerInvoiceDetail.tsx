import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Link, useParams } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { ErrorState, Section, StatusBadge } from '@/components/page'
import { RecordHeader } from '@/components/record'
import { RelatedDocuments, type RelatedDoc } from '@/components/related-documents'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { formatDate, formatDateTime, formatMoney } from '@/lib/format'
import { useMe } from '@/shell/me'
import { PrintButton, PrintSheet } from '@/components/print'
import { useDocumentSigners } from '@/lib/signers'
import { EmailButton, SentEmails } from '@/components/email-document'
import { fxFacts, SetRate } from '@/components/doc-rate'
import { ProductCell } from '@/components/cells'

type Line = components['schemas']['CustomerInvoiceLine']

const LINES: GridColumn<Line>[] = [
  { id: 'no', header: '#', kind: 'number', value: (l) => l.line_no },
  { id: 'product', header: 'Product', value: (l) => l.product_name, render: (l) => <ProductCell name={l.product_name} sku={l.sku} /> },
  { id: 'delivery', header: 'Delivery', kind: 'mono', value: (l) => l.delivery_number, render: (l) => <Link className="underline-offset-4 hover:underline" to={`/deliveries/${l.delivery_id}`}>{l.delivery_number}</Link> },
  { id: 'qty', header: 'Quantity', kind: 'number', value: (l) => l.quantity },
  { id: 'price', header: 'Unit price', kind: 'amount', value: (l) => l.unit_price },
  { id: 'amount', header: 'Amount', kind: 'amount', value: (l) => l.line_total },
  { id: 'rate', header: 'Tax %', kind: 'number', value: (l) => l.tax_rate },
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

export default function CustomerInvoiceDetail() {
  const { id = '' } = useParams()
  const qc = useQueryClient()
  const { can } = useMe()
  const { signatures } = useDocumentSigners('customer-invoice', id, [{ label: 'Prepared by', action: 'prepared' }, { label: 'Authorised by', action: 'posted' }])
  const q = useQuery({ queryKey: ['customer-invoice', id], queryFn: () => ok(api.GET('/customer-invoices/{id}', { params: { path: { id } } })) })
  const refresh = async () => {
    for (const k of ['customer-invoice', 'customer-invoices', 'order-billing']) await qc.invalidateQueries({ queryKey: [k] })
  }
  const post = useMutation({ mutationFn: () => ok(api.POST('/customer-invoices/{id}/post', { params: { path: { id } } })), onSuccess: refresh })
  const voidIt = useMutation({ mutationFn: () => ok(api.POST('/customer-invoices/{id}/void', { params: { path: { id } }, body: {} })), onSuccess: refresh })
  if (q.isPending) return <div className="space-y-4" role="status" aria-label="Loading invoice"><Skeleton className="h-10 w-72" /><Skeleton className="h-64 w-full" /></div>
  if (q.error) return <ErrorState error={q.error} onRetry={() => q.refetch()} />
  const { header: h, lines, receipts } = q.data
  const entry = (eid: string, label: string) => <Link className="underline-offset-4 hover:underline" to={`/journal-entries/${eid}`}>{label}</Link>
  const deliveries = [...new Map(lines.map((l) => [l.delivery_id, l.delivery_number])).entries()]
  const before: RelatedDoc[] = [
    { kind: 'Sales order', label: h.sales_order_number, to: `/sales-orders/${h.sales_order_id}` },
    ...deliveries.map(([did, number]) => ({ kind: 'Delivery', label: number, to: `/deliveries/${did}` })),
  ]
  const after: RelatedDoc[] = [
    ...receipts.map((r) => ({ kind: 'Receipt', label: r.number, to: '/customer-receipts', status: r.status })),
    ...(h.journal_entry_id ? [{ kind: 'Journal entry', label: 'Posting entry', to: `/journal-entries/${h.journal_entry_id}` }] : []),
    ...(h.void_entry_id ? [{ kind: 'Journal entry', label: 'Reversing entry', to: `/journal-entries/${h.void_entry_id}` }] : []),
  ]

  return (
    <div className="space-y-6">
      <RecordHeader title={h.number} meta={<StatusBadge status={h.payment_status ?? h.status} />}
        actions={<>
          <PrintButton label={`Invoice ${h.number}`} /><EmailButton docType="customer_invoice" docId={id} />
          {h.status === 'draft' && can('customer_invoice.write') && <SetRate kind="customer_invoice" id={id} current={h.exchange_rate} currency={h.currency} base={h.base_currency} queryKeys={[['customer-invoice', id]]} />}
          {h.status === 'draft' && can('customer_invoice.post') && <Button disabled={post.isPending} onClick={() => post.mutate()}>Post</Button>}
          {h.status === 'posted' && can('customer_invoice.post') && <Button variant="outline" disabled={voidIt.isPending} onClick={() => voidIt.mutate()}>Void invoice</Button>}
        </>}
        facts={[
          { label: 'Customer', value: h.customer_name },
          { label: 'Sales order', value: <Link className="underline-offset-4 hover:underline" to={`/sales-orders/${h.sales_order_id}`}>{h.sales_order_number}</Link> },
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
          ...(h.void_entry_id ? [{ label: 'Voided by', value: entry(h.void_entry_id, 'reversing entry') }] : []),
        ]} />
      {(post.error || voidIt.error) && <p role="alert" className="text-sm text-destructive">{(post.error ?? voidIt.error)?.message}</p>}
      <Section title="Lines" description={`${lines.length} lines. Posting credits revenue for the net and each tax code to its tax account; an ad-hoc rate stays inside revenue.`}>
        <DataGrid caption="Invoice lines" columns={LINES} rows={lines} getRowId={(l) => String(l.line_no)} columnPicker={false} />
      </Section>
      {q.data.taxes.length > 0 && (
        <Section title="Tax by code" description="What each line was taxed with when the invoice was entered.">
          <DataGrid caption="Tax by code" columns={TAXES} rows={q.data.taxes} getRowId={(t) => `${t.line_no}:${t.code ?? 'adhoc'}`} columnPicker={false} />
        </Section>
      )}
      <RelatedDocuments before={before} after={after} />
      <SentEmails docType="customer_invoice" docId={id} />
      <PrintSheet docType="customer_invoice" title="Invoice" number={h.number} date={h.invoice_date}
        parties={[{ label: 'Bill to', lines: [h.customer_name] }, { label: 'Order', lines: [h.sales_order_number] }]}
        facts={[['Due', h.due_date], ['Currency', h.currency]]}
        columns={[{ header: '#' }, { header: 'Product' }, { header: 'Delivery' }, { header: 'Quantity', align: 'right' }, { header: 'Unit price', align: 'right' }, { header: 'Amount', align: 'right' }, { header: 'Tax', align: 'right' }]}
        rows={lines.map((l) => [l.line_no, `${l.product_name} (${l.sku})`, l.delivery_number, l.quantity, l.unit_price, l.line_total, `${l.tax_amount} (${l.tax_rate}%)`])}
        totals={[['Subtotal', h.subtotal], ['Tax', h.tax_total], [`Total ${h.currency}`, h.total], ...(Number(h.paid) > 0 ? [['Paid', h.paid], ['Balance due', h.open]] as [string, string][] : [])]}
        signatures={signatures} />
    </div>
  )
}
