import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { Link, useParams } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { ErrorState, MessageStrip, Section, StatusBadge } from '@/components/page'
import { RecordHeader } from '@/components/record'
import { RelatedDocuments } from '@/components/related-documents'
import { useStockJournalDocs } from '@/components/stock-journals'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { Textarea } from '@/components/ui/textarea'
import { formatDateTime, formatQty } from '@/lib/format'
import { useMe } from '@/shell/me'
import { PrintButton, PrintSheet } from '@/components/print'
import { ProductCell } from '@/components/cells'

type Line = components['schemas']['DeliveryLine']

const columns = (unit: Map<string, string>): GridColumn<Line>[] => [
  { id: 'product', header: 'Product', value: (l) => l.product_name, render: (l) => <ProductCell name={l.product_name} sku={l.sku} /> },
  { id: 'qty', header: 'Quantity', kind: 'number', value: (l) => `${l.quantity} ${unit.get(l.sales_order_line_id) ?? ''}`.trim() },
]

export default function DeliveryDetail() {
  const { id = '' } = useParams()
  const { can } = useMe()
  const qc = useQueryClient()
  const [reversing, setReversing] = useState(false)
  const [reason, setReason] = useState('')
  const d = useQuery({ queryKey: ['delivery', id], queryFn: () => ok(api.GET('/deliveries/{id}', { params: { path: { id } } })) })
  const orderId = d.data?.sales_order_id
  const billing = useQuery({
    queryKey: ['order-billing', orderId], enabled: !!orderId && can('customer_invoice.read'),
    queryFn: () => ok(api.GET('/sales-orders/{id}/billing', { params: { path: { id: orderId ?? '' } } })),
  })
  // The delivery lines carry no unit; the order they came from does.
  const order = useQuery({ queryKey: ['sales-order', orderId], enabled: !!orderId, queryFn: () => ok(api.GET('/sales-orders/{id}', { params: { path: { id: orderId ?? '' } } })) })
  const journals = useStockJournalDocs('delivery', [id])
  const reverse = useMutation({
    mutationFn: () => ok(api.POST('/deliveries/{id}/reverse', { params: { path: { id } }, body: { reason } })),
    onSuccess: async () => {
      setReversing(false); setReason('')
      for (const key of ['delivery', 'deliveries', 'sales-orders', 'sales-order', 'stock', 'stock-journals']) await qc.invalidateQueries({ queryKey: [key] })
    },
  })
  if (d.isPending) return <div className="space-y-4" role="status" aria-label="Loading delivery"><Skeleton className="h-10 w-72" /><Skeleton className="h-64 w-full" /></div>
  if (d.error) return <ErrorState error={d.error} onRetry={() => d.refetch()} />
  const r = d.data
  const mine = billing.data?.lines.filter((l) => l.delivery_id === id) ?? []
  const delivered = mine.reduce((n, l) => n + Number(l.delivered), 0)
  const invoiced = mine.reduce((n, l) => n + Number(l.invoiced), 0)
  const invoicing = !billing.data || r.reversal_reason ? null : invoiced === 0 ? 'not_invoiced' : invoiced >= delivered ? 'invoiced' : 'partly_invoiced'
  return (
    <div className="space-y-6">
      <RecordHeader title={r.number}
        actions={<><PrintButton label={`Delivery note ${r.number}`} />{can('delivery.reverse') && !r.reversal_reason && <Button variant="outline" onClick={() => { reverse.reset(); setReversing(true) }}>Reverse delivery</Button>}</>}
        facts={[
          { label: 'Sales order', value: <Link className="underline-offset-4 hover:underline" to={`/sales-orders/${r.sales_order_id}`}>{r.order_number}</Link> },
          { label: 'Customer', value: r.customer_name },
          { label: 'Warehouse', value: r.warehouse_code },
          { label: 'Delivered', value: formatDateTime(r.delivered_at) },
          ...(invoicing ? [{ label: 'Invoicing', value: <StatusBadge status={invoicing} /> }] : []),
        ]} />
      {r.reversal_reason && <MessageStrip tone="warning" title={`Reversed ${r.reversed_at ? formatDateTime(r.reversed_at) : ''}`}>{r.reversal_reason}. The stock went back into the warehouse.</MessageStrip>}
      {r.notes && <p className="rounded-card bg-muted px-5 py-3 text-sm"><span className="text-muted-foreground">Notes </span>{r.notes}</p>}
      <Section title="Items" description="What left the warehouse.">
        <DataGrid caption="Delivery items" columns={columns(new Map((order.data?.lines ?? []).map((l) => [l.id, l.unit_code])))} rows={r.lines} getRowId={(l) => l.sales_order_line_id} columnPicker={false} />
      </Section>
      <RelatedDocuments
        before={[{ kind: 'Sales order', label: r.order_number, to: `/sales-orders/${r.sales_order_id}` }]}
        after={[...(billing.data?.invoices ?? []).filter((i) => i.delivery_ids.includes(id)).map((i) => ({ kind: 'Invoice', label: i.number, to: `/customer-invoices/${i.id}`, status: i.status })), ...journals]} />
      <PrintSheet docType="delivery" title="Delivery note" number={r.number} date={formatDateTime(r.delivered_at)}
        parties={[{ label: 'Deliver to', lines: [r.customer_name] }, { label: 'Order', lines: [r.order_number] }]}
        facts={[['Ship from', r.warehouse_code], ['Status', r.reversal_reason ? `Reversed: ${r.reversal_reason}` : null]]}
        columns={[{ header: 'Product' }, { header: 'Quantity', align: 'right' }]}
        rows={r.lines.map((l) => [`${l.product_name} (${l.sku})`, `${formatQty(l.quantity)} ${order.data?.lines.find((o) => o.id === l.sales_order_line_id)?.unit_code ?? ''}`.trim()])}
        notes={r.notes} signatures={['Dispatched by', 'Received by (name, date)']} />
      <FormDialog title={`Reverse ${r.number}`} description="The stock goes back by a reversing movement and the order's quantities re-open. This can be done once."
        open={reversing} onOpenChange={setReversing} onSubmit={() => reverse.mutate()} pending={reverse.isPending} error={reverse.error} submitLabel="Reverse delivery">
        <Field label="Reason" htmlFor="reverse-reason" hint="1 to 500 characters.">
          <Textarea id="reverse-reason" value={reason} maxLength={500} required onChange={(e) => setReason(e.target.value)} />
        </Field>
      </FormDialog>
    </div>
  )
}
