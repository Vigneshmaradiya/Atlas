import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { useParams } from 'react-router'
import { toast } from 'sonner'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { ErrorState, MessageStrip, Section, StatusBadge } from '@/components/page'
import { RecordHeader } from '@/components/record'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { Textarea } from '@/components/ui/textarea'
import { formatDate, formatMoney } from '@/lib/format'
import { useMe } from '@/shell/me'

type Order = components['schemas']['IncomingOrder']
type Line = Order['lines'][number]
type Dialog = 'confirm' | 'reject' | 'ship' | 'invoice' | null
const today = () => new Date().toISOString().slice(0, 10)
const inDays = (n: number) => new Date(Date.now() + n * 86_400_000).toISOString().slice(0, 10)

export default function IncomingOrderDetail() {
  const { id = '' } = useParams()
  const qc = useQueryClient()
  const { can } = useMe()
  const canAnswer = can('partner_message.send')
  const [dialog, setDialog] = useState<Dialog>(null)
  const [qty, setQty] = useState<Record<number, string>>({})
  const [dates, setDates] = useState<Record<number, string>>({})
  const [reason, setReason] = useState('')
  const [ship, setShip] = useState({ ship_date: today(), arrival: '', reference: '' })
  const [inv, setInv] = useState({ number: '', date: today(), due: inDays(30) })
  const order = useQuery({ queryKey: ['incoming-order', id], queryFn: () => ok(api.GET('/incoming-orders/{id}', { params: { path: { id } } })) })
  const o = order.data

  const run = useMutation({
    mutationFn: async (kind: Exclude<Dialog, null>) => {
      const params = { params: { path: { id } } }
      if (kind === 'confirm') return ok(api.POST('/incoming-orders/{id}/confirm', { ...params, body: { lines: (o?.lines ?? []).map((l) => ({ line_no: l.line_no, quantity: qty[l.line_no] ?? l.quantity, date: dates[l.line_no] || null })) } }))
      if (kind === 'reject') return ok(api.POST('/incoming-orders/{id}/reject', { ...params, body: { reason } }))
      if (kind === 'ship') return ok(api.POST('/incoming-orders/{id}/ship', { ...params, body: { ship_date: ship.ship_date, expected_arrival: ship.arrival || null, reference: ship.reference || null, lines: [] } }))
      return ok(api.POST('/incoming-orders/{id}/invoice', { ...params, body: { invoice_number: inv.number, invoice_date: inv.date, due_date: inv.due } }))
    },
    onSuccess: async (_, kind) => {
      toast.success({ confirm: 'Order confirmed. The customer has been told.', reject: 'Order rejected. The customer has been told.', ship: 'Ship notice sent.', invoice: 'Invoice sent. The customer receives it as a draft.' }[kind])
      setDialog(null)
      await Promise.all([qc.invalidateQueries({ queryKey: ['incoming-order', id] }), qc.invalidateQueries({ queryKey: ['incoming-orders'] })])
    },
  })
  const open = (d: Exclude<Dialog, null>) => { run.reset(); setDialog(d) }

  if (order.isPending) return <Skeleton className="h-40 w-full" />
  if (order.error || !o) return <ErrorState error={order.error ?? new Error('Not found')} onRetry={() => order.refetch()} />
  const money = (v: string) => formatMoney(v, o.currency)
  const columns: GridColumn<Line>[] = [
    { id: 'no', header: '#', kind: 'number', value: (l) => l.line_no },
    { id: 'item', header: 'Item', value: (l) => l.description, render: (l) => <span>{l.description} <span className="font-mono text-xs text-muted-foreground">{l.sku}</span></span> },
    { id: 'qty', header: 'Quantity', kind: 'number', value: (l) => `${l.quantity} ${l.unit}` },
    { id: 'price', header: 'Unit price', kind: 'money', value: (l) => l.unit_price, currency: () => o.currency },
    { id: 'cq', header: 'Confirmed', kind: 'number', value: (l) => (l.confirmed_quantity ? `${l.confirmed_quantity} ${l.unit}` : '') },
    { id: 'cd', header: 'Confirmed date', value: (l) => l.confirmed_date ?? '', render: (l) => (l.confirmed_date ? formatDate(l.confirmed_date) : '') },
  ]
  const confirmed = o.status === 'confirmed'
  return (
    <div className="space-y-6">
      <RecordHeader title={<>{o.buyer_po_number} <StatusBadge status={o.status === 'received' ? 'needs_answer' : o.status} /></>}
        actions={canAnswer && <>
          {o.status === 'received' && <><Button onClick={() => open('confirm')}>Confirm order</Button><Button variant="outline" onClick={() => open('reject')}>Reject</Button></>}
          {confirmed && !o.shipped_at && <Button onClick={() => open('ship')}>Send ship notice</Button>}
          {confirmed && !o.invoiced_at && <Button variant="outline" onClick={() => open('invoice')}>Send invoice</Button>}
        </>}
        facts={[{ label: `Total, ${o.currency}`, value: <span className="text-lg tabular-nums">{money(o.total)}</span> }, { label: 'Customer', value: o.customer_name },
          { label: 'Wanted by', value: o.requested_date ? formatDate(o.requested_date) : 'Not set' }, { label: 'Received', value: formatDate(o.created_at) },
          ...(o.shipped_at ? [{ label: 'Shipped', value: formatDate(o.shipped_at) }] : []), ...(o.invoiced_at ? [{ label: 'Invoiced', value: formatDate(o.invoiced_at) }] : [])]} />
      {o.status === 'received' && <MessageStrip tone="info" title="This order needs your answer">Confirm the quantities and dates you can deliver, or reject it with a reason. Your customer sees the answer on their purchase order.</MessageStrip>}
      {o.status === 'rejected' && <MessageStrip tone="warning" title="You rejected this order">{o.reject_reason}</MessageStrip>}
      {o.notes && <p className="rounded-lg bg-muted px-4 py-3 text-sm"><span className="text-muted-foreground">Customer notes </span>{o.notes}</p>}
      <Section title="Items" description={`${o.lines.length} ${o.lines.length === 1 ? 'line' : 'lines'}, as your customer ordered them`}>
        <DataGrid caption="Incoming order items" columns={columns} rows={o.lines} getRowId={(l) => String(l.line_no)} />
      </Section>

      <FormDialog title={`Confirm ${o.buyer_po_number}`} wide open={dialog === 'confirm'} onOpenChange={(v) => !v && setDialog(null)} onSubmit={() => run.mutate('confirm')} pending={run.isPending} error={run.error} submitLabel="Confirm order"
        description="Say how much of each line you will deliver and when. Use 0 for a line you cannot supply.">
        {o.lines.map((l) => (
          <div key={l.line_no} className="grid items-end gap-3 sm:grid-cols-[1fr_9rem_11rem]">
            <p className="text-sm"><span className="font-medium">{l.description}</span> <span className="text-muted-foreground">ordered {l.quantity} {l.unit}</span></p>
            <Field label="Quantity" htmlFor={`cq-${l.line_no}`}><Input id={`cq-${l.line_no}`} inputMode="decimal" required value={qty[l.line_no] ?? l.quantity} onChange={(e) => setQty({ ...qty, [l.line_no]: e.target.value })} /></Field>
            <Field label="Date" htmlFor={`cd-${l.line_no}`}><Input id={`cd-${l.line_no}`} type="date" value={dates[l.line_no] ?? o.requested_date ?? ''} onChange={(e) => setDates({ ...dates, [l.line_no]: e.target.value })} /></Field>
          </div>
        ))}
      </FormDialog>
      <FormDialog title={`Reject ${o.buyer_po_number}`} open={dialog === 'reject'} onOpenChange={(v) => !v && setDialog(null)} onSubmit={() => run.mutate('reject')} pending={run.isPending} error={run.error} submitLabel="Reject order">
        <Field label="Reason" htmlFor="reject-reason" hint="1 to 500 characters. Your customer sees it."><Textarea id="reject-reason" required maxLength={500} value={reason} onChange={(e) => setReason(e.target.value)} /></Field>
      </FormDialog>
      <FormDialog title="Send a ship notice" open={dialog === 'ship'} onOpenChange={(v) => !v && setDialog(null)} onSubmit={() => run.mutate('ship')} pending={run.isPending} error={run.error} submitLabel="Send ship notice"
        description="Tells your customer what ships (everything you confirmed) and when. They still receive the goods themselves.">
        <div className="grid gap-4 sm:grid-cols-2">
          <Field label="Ship date" htmlFor="ship-date"><Input id="ship-date" type="date" required value={ship.ship_date} onChange={(e) => setShip({ ...ship, ship_date: e.target.value })} /></Field>
          <Field label="Expected arrival" htmlFor="ship-arrival"><Input id="ship-arrival" type="date" value={ship.arrival} onChange={(e) => setShip({ ...ship, arrival: e.target.value })} /></Field>
          <Field label="Carrier or tracking reference" htmlFor="ship-ref"><Input id="ship-ref" maxLength={100} value={ship.reference} onChange={(e) => setShip({ ...ship, reference: e.target.value })} /></Field>
        </div>
      </FormDialog>
      <FormDialog title="Send an invoice" open={dialog === 'invoice'} onOpenChange={(v) => !v && setDialog(null)} onSubmit={() => run.mutate('invoice')} pending={run.isPending} error={run.error} submitLabel="Send invoice"
        description="Invoices the confirmed quantities at the ordered prices. Your customer receives a draft that they match and post themselves.">
        <div className="grid gap-4 sm:grid-cols-3">
          <Field label="Invoice number" htmlFor="inv-number"><Input id="inv-number" required maxLength={50} value={inv.number} onChange={(e) => setInv({ ...inv, number: e.target.value })} /></Field>
          <Field label="Invoice date" htmlFor="inv-date"><Input id="inv-date" type="date" required value={inv.date} onChange={(e) => setInv({ ...inv, date: e.target.value })} /></Field>
          <Field label="Due date" htmlFor="inv-due"><Input id="inv-due" type="date" required value={inv.due} onChange={(e) => setInv({ ...inv, due: e.target.value })} /></Field>
        </div>
      </FormDialog>
    </div>
  )
}
