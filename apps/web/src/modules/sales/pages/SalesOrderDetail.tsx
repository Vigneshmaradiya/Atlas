import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { Link, useParams } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { EmptyState, ErrorState, MessageStrip, Section, StatusBadge } from '@/components/page'
import { RecordHeader } from '@/components/record'
import { RelatedDocuments, type RelatedDoc } from '@/components/related-documents'
import { AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle } from '@/components/ui/alert-dialog'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { Textarea } from '@/components/ui/textarea'
import { formatAmount, formatDate, formatMoney } from '@/lib/format'
import { useMe } from '@/shell/me'
import { PrintButton, PrintSheet } from '@/components/print'
import { useDocumentSigners } from '@/lib/signers'
import { EmailButton, SentEmails } from '@/components/email-document'
import { fxFacts } from '@/components/doc-rate'
import { ProductCell } from '@/components/cells'

type Line = components['schemas']['SalesLine']
type Delivery = components['schemas']['DeliveryHeader']

const left = (l: Line) => (Number(l.quantity) - Number(l.delivered_quantity)).toString()

const lineColumns = (currency: string): GridColumn<Line>[] => [
  { id: 'no', header: '#', kind: 'number', value: (l) => l.line_no },
  { id: 'product', header: 'Product', value: (l) => l.product_name, render: (l) => <ProductCell name={l.product_name} sku={l.sku} /> },
  { id: 'qty', header: 'Quantity', kind: 'number', value: (l) => `${l.quantity} ${l.unit_code}` },
  { id: 'delivered', header: 'Delivered', kind: 'number', value: (l) => `${l.delivered_quantity} ${l.unit_code}` },
  { id: 'price', header: 'Unit price', kind: 'money', value: (l) => l.unit_price, currency: () => currency },
  { id: 'total', header: 'Line total', kind: 'money', value: (l) => l.line_total, currency: () => currency },
  { id: 'tax', header: 'Tax', kind: 'money', value: (l) => l.tax_amount, currency: () => currency, render: (l) => <span>{formatAmount(l.tax_amount)}{l.tax_inclusive ? ' (incl.)' : ''}</span> },
]

const deliveryColumns: GridColumn<Delivery>[] = [
  { id: 'number', header: 'Delivery', kind: 'mono', value: (d) => d.number, render: (d) => <Link className="font-medium underline-offset-4 hover:underline" to={`/deliveries/${d.id}`}>{d.number}</Link> },
  { id: 'date', header: 'Delivered', kind: 'date', value: (d) => d.delivered_at },
  { id: 'state', header: 'State', value: (d) => (d.reversal_reason ? `Reversed: ${d.reversal_reason}` : 'Posted') },
]

export default function SalesOrderDetail() {
  const { id = '' } = useParams()
  const { can } = useMe()
  const qc = useQueryClient()
  const [cancelling, setCancelling] = useState(false)
  const [overriding, setOverriding] = useState(false)
  const [reason, setReason] = useState('')
  const [delivering, setDelivering] = useState(false)
  const [qty, setQty] = useState<Record<string, string>>({})
  const [notes, setNotes] = useState('')
  const { signatures } = useDocumentSigners('sales-order', id, [{ label: 'Prepared by', action: 'prepared' }, { label: 'Authorised by', action: 'approved' }])
  const order = useQuery({ queryKey: ['sales-order', id], queryFn: () => ok(api.GET('/sales-orders/{id}', { params: { path: { id } } })) })
  const deliveries = useQuery({
    queryKey: ['sales-order', id, 'deliveries'], enabled: can('delivery.read'),
    queryFn: () => ok(api.GET('/sales-orders/{id}/deliveries', { params: { path: { id }, query: { limit: 100 } } })),
  })
  const billing = useQuery({
    queryKey: ['order-billing', id], enabled: can('customer_invoice.read'),
    queryFn: () => ok(api.GET('/sales-orders/{id}/billing', { params: { path: { id } } })),
  })
  const invalidate = async () => {
    await qc.invalidateQueries({ queryKey: ['order-billing', id] })
    await qc.invalidateQueries({ queryKey: ['sales-order', id] })
    await qc.invalidateQueries({ queryKey: ['sales-orders'] })
    await qc.invalidateQueries({ queryKey: ['deliveries'] })
    await qc.invalidateQueries({ queryKey: ['stock'] })
    await qc.invalidateQueries({ queryKey: ['stock-reservations'] })
  }
  const confirm = useMutation({
    mutationFn: (override: string | null) => ok(api.POST('/sales-orders/{id}/confirm', { params: { path: { id } }, body: { override_reason: override } })),
    onSuccess: async () => { setOverriding(false); setReason(''); await invalidate() },
  })
  const cancel = useMutation({
    mutationFn: () => ok(api.POST('/sales-orders/{id}/cancel', { params: { path: { id } } })),
    onSuccess: async () => { setCancelling(false); await invalidate() },
  })
  const deliver = useMutation({
    mutationFn: () => ok(api.POST('/sales-orders/{id}/deliveries', { params: { path: { id } }, body: {
      notes: notes || null,
      lines: Object.entries(qty).filter(([, v]) => v !== '' && Number(v) > 0).map(([sales_order_line_id, quantity]) => ({ sales_order_line_id, quantity })),
    } })),
    onSuccess: async () => { setDelivering(false); setQty({}); setNotes(''); await invalidate() },
  })

  if (order.isPending) return <div className="space-y-4" role="status" aria-label="Loading sales order"><Skeleton className="h-10 w-72" /><Skeleton className="h-64 w-full" /></div>
  if (order.error) return <ErrorState error={order.error} onRetry={() => order.refetch()} />
  const o = order.data
  const canDeliver = can('delivery.write') && (o.status === 'confirmed' || o.status === 'partially_delivered')
  const overLimit = confirm.error?.message.includes('credit limit') ?? false
  const busy = confirm.isPending || cancel.isPending
  const error = confirm.error ?? cancel.error
  return (
    <div className="space-y-6">
      <RecordHeader title={<>{o.number} <StatusBadge status={o.status} /></>}
        actions={<>
          <PrintButton label={`Sales order ${o.number}`} /><EmailButton docType="sales_order" docId={id} />
          {o.status === 'draft' && can('sales_order.write') && <Button variant="outline" render={<Link to={`/sales-orders/${id}/edit`} />}>Edit</Button>}
          {o.status === 'draft' && can('sales_order.confirm') && <Button disabled={busy} onClick={() => confirm.mutate(null)}>Confirm order</Button>}
          {o.status === 'draft' && overLimit && can('sales_order.credit_override') && <Button variant="outline" onClick={() => setOverriding(true)}>Confirm over the credit limit</Button>}
          {can('customer_invoice.write') && billing.data && billing.data.lines.some((l) => Number(l.remaining) > 0) && <Button variant="outline" render={<Link to={`/customer-invoices/new?order=${id}`} />}>Create invoice</Button>}
          {canDeliver && <Button onClick={() => { deliver.reset(); setQty({}); setDelivering(true) }}>Deliver</Button>}
          {(o.status === 'draft' || o.status === 'confirmed') && can('sales_order.write') && <Button variant="outline" disabled={busy} onClick={() => setCancelling(true)}>Cancel order</Button>}
        </>}
        facts={[
          { label: `Total, ${o.currency}`, value: <span className="text-lg tabular-nums">{formatMoney(o.total, o.currency)}</span> },
          { label: 'Customer', value: o.customer_name },
          { label: 'Ship from warehouse', value: o.warehouse_code },
          { label: 'Order date', value: formatDate(o.order_date) },
          { label: 'Delivery date', value: o.delivery_date ? formatDate(o.delivery_date) : 'Not set' },
          ...fxFacts(o),
          { label: 'Stock', value: o.reserve_stock ? 'Reserved on confirm' : 'Not reserved' },
          ...(billing.data ? [{ label: 'Invoicing', value: <StatusBadge status={billing.data.status} /> }] : []),
          ...(o.quotation_id ? [{ label: 'From', value: <Link className="underline-offset-4 hover:underline" to={`/quotations/${o.quotation_id}`}>Quotation</Link> }] : []),
        ]} />
      {error && <p role="alert" className="text-sm text-destructive">{error.message}</p>}
      {o.credit_override_reason && <MessageStrip tone="warning" title="Confirmed over the credit limit">{o.credit_override_reason}</MessageStrip>}
      {o.notes && <p className="rounded-card bg-muted px-5 py-3 text-sm"><span className="text-muted-foreground">Notes </span>{o.notes}</p>}
      <Section title="Items" description={`${o.lines.length} ${o.lines.length === 1 ? 'line' : 'lines'}. Tax per line is computed by the server; an inclusive price is gross.`}>
        <DataGrid caption="Order items" columns={lineColumns(o.currency)} rows={o.lines} getRowId={(l) => l.id} columnPicker={false} />
      </Section>
      {can('delivery.read') && (
        <Section title="Deliveries" description="Each delivery issues stock at once. Open one to reverse it.">
          <DataGrid caption="Deliveries of this order" columns={deliveryColumns} rows={deliveries.data?.items} getRowId={(d) => d.id} columnPicker={false} loading={deliveries.isFetching} error={deliveries.error}
            empty={<EmptyState title="Nothing delivered yet" />} />
        </Section>
      )}

      <RelatedDocuments
        before={o.quotation_id ? [{ kind: 'Quotation', label: 'Quotation', to: `/quotations/${o.quotation_id}` }] : []}
        after={[
          ...(deliveries.data?.items ?? []).map((d): RelatedDoc => ({ kind: 'Delivery', label: d.reversal_reason ? `${d.number} (reversed)` : d.number, to: `/deliveries/${d.id}` })),
          ...(billing.data?.invoices ?? []).map((i): RelatedDoc => ({ kind: 'Invoice', label: i.number, to: `/customer-invoices/${i.id}`, status: i.status })),
        ]} />

      <SentEmails docType="sales_order" docId={id} />
      <PrintSheet docType="sales_order" title="Sales order" number={o.number} date={formatDate(o.order_date)}
        parties={[{ label: 'Customer', lines: [o.customer_name] }]}
        facts={[['Currency', o.currency], ['Delivery date', o.delivery_date ? formatDate(o.delivery_date) : null], ['Ship from', o.warehouse_code]]}
        columns={[{ header: '#' }, { header: 'Product' }, { header: 'Quantity', align: 'right' }, { header: 'Unit price', align: 'right' }, { header: 'Line total', align: 'right' }]}
        rows={o.lines.map((l) => [l.line_no, `${l.product_name} (${l.sku})`, `${l.quantity} ${l.unit_code}`, formatMoney(l.unit_price, o.currency), formatMoney(l.line_total, o.currency)])}
        totals={[['Total', formatMoney(o.total, o.currency)]]}
        notes={o.notes} signatures={[...signatures, 'Customer acceptance']} />

      <FormDialog title={`Deliver ${o.number}`} description="Enter what is leaving the warehouse now. Leave a line empty to deliver none of it. Part-deliveries are fine." open={delivering} onOpenChange={setDelivering}
        onSubmit={() => deliver.mutate()} pending={deliver.isPending} error={deliver.error} submitLabel="Post delivery" wide
        disabled={!Object.values(qty).some((v) => Number(v) > 0)}>
        <div className="space-y-3">
          {o.lines.filter((l) => Number(left(l)) > 0).map((l) => (
            <Field key={l.id} label={`${l.product_name} (${l.sku})`} htmlFor={`dq-${l.line_no}`} hint={`${left(l)} ${l.unit_code} left to deliver`}>
              <Input id={`dq-${l.line_no}`} inputMode="decimal" pattern="[0-9]+(\.[0-9]{1,4})?" placeholder="0" value={qty[l.id] ?? ''} onChange={(e) => setQty({ ...qty, [l.id]: e.target.value })} />
            </Field>
          ))}
          <Field label="Notes" htmlFor="d-notes"><Input id="d-notes" maxLength={1000} value={notes} onChange={(e) => setNotes(e.target.value)} /></Field>
        </div>
      </FormDialog>

      <FormDialog title={`Confirm ${o.number} over the credit limit`} description="This is recorded on the order and in the audit log. Give the reason."
        open={overriding} onOpenChange={setOverriding} onSubmit={() => confirm.mutate(reason)} pending={confirm.isPending} error={confirm.error} submitLabel="Confirm anyway">
        <Field label="Reason" htmlFor="override-reason" hint="1 to 500 characters.">
          <Textarea id="override-reason" value={reason} maxLength={500} required onChange={(e) => setReason(e.target.value)} />
        </Field>
      </FormDialog>

      <AlertDialog open={cancelling} onOpenChange={setCancelling}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Cancel {o.number}?</AlertDialogTitle>
            <AlertDialogDescription>The order is closed for good and any stock set aside for it is released.</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Keep order</AlertDialogCancel>
            <AlertDialogAction onClick={(e) => { e.preventDefault(); cancel.mutate() }} disabled={cancel.isPending}>Cancel order</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
