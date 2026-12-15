import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { Link, useNavigate, useSearchParams } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { OptionSelect } from '@/components/controls'
import { Field } from '@/components/form'
import { PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { noTax, taxBody, type TaxPick } from '@/components/tax-pick'
import { TaxSelect } from '@/components/tax-select'
import { ProductCell } from '@/components/cells'

const QTY = '[0-9]+(\\.[0-9]{1,4})?'
const RATE = '[0-9]{1,3}(\\.[0-9]{1,2})?'
const today = () => new Date().toISOString().slice(0, 10)

/** Enters a draft invoice for what a sales order delivered and has not been invoiced yet. `?order=` prefills it from that order. */
export default function CustomerInvoiceForm() {
  const navigate = useNavigate()
  const qc = useQueryClient()
  const [params] = useSearchParams()
  const orders = useQuery({ queryKey: ['sales-orders', 'invoiceable'], queryFn: () => ok(api.GET('/sales-orders', { params: { query: { limit: 200 } } })) })
  const options = (orders.data?.items ?? [])
    .filter((o) => ['partially_delivered', 'delivered'].includes(o.status))
    .map((o) => ({ value: o.id, label: `${o.number} ${o.customer_name}` }))
  const [picked, setPicked] = useState(params.get('order') ?? '')
  const orderId = picked || options[0]?.value || ''
  const billing = useQuery({ queryKey: ['order-billing', orderId], enabled: !!orderId, queryFn: () => ok(api.GET('/sales-orders/{id}/billing', { params: { path: { id: orderId } } })) })
  const open = (billing.data?.lines ?? []).filter((l) => Number(l.remaining) > 0)
  const [invoiceDate, setInvoiceDate] = useState(today)
  const [dueDate, setDueDate] = useState('')
  const [qty, setQty] = useState<Record<string, string>>({})
  const [rate, setRate] = useState<Record<string, string>>({})
  const [tax, setTax] = useState<Record<string, TaxPick>>({})
  const key = (l: { delivery_id: string; sales_order_line_id: string }) => `${l.delivery_id}:${l.sales_order_line_id}`
  // Prefilled with everything still to invoice; clear a field to leave that line out.
  const value = (l: (typeof open)[number]) => qty[key(l)] ?? l.remaining
  const lines = open.filter((l) => Number(value(l) || 0) > 0)

  const save = useMutation({
    mutationFn: () => ok(api.POST('/customer-invoices', { body: {
      sales_order_id: orderId, invoice_date: invoiceDate, due_date: dueDate || null,
      lines: lines.map((l) => ({ delivery_id: l.delivery_id, sales_order_line_id: l.sales_order_line_id, quantity: value(l), tax_rate: tax[key(l)]?.code || tax[key(l)]?.group ? null : rate[key(l)] || null, ...taxBody(tax[key(l)] ?? noTax) })),
    } })),
    onSuccess: async (i) => {
      await qc.invalidateQueries({ queryKey: ['customer-invoices'] })
      await qc.invalidateQueries({ queryKey: ['order-billing'] })
      navigate(`/customer-invoices/${i.header.id}`)
    },
  })
  const submit = (e: FormEvent) => { e.preventDefault(); save.mutate() }
  const orderOptions = orderId && !options.some((o) => o.value === orderId) ? [{ value: orderId, label: 'Selected order' }, ...options] : options

  return (
    <form onSubmit={submit} className="space-y-6 pb-24">
      <PageHeader title="New customer invoice" description="Saved as a draft. Prices come from the sales order. Each line takes the order line's tax code or group, or pick another, or type an ad-hoc rate. Coded tax is booked to its tax account when the invoice is posted; an ad-hoc rate stays inside revenue." />
      <section aria-labelledby="ci-details" className="space-y-4 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
        <h2 id="ci-details" className="text-base font-semibold">Details</h2>
        <div className="grid gap-4 sm:grid-cols-3">
          <Field label="Sales order"><OptionSelect label="Sales order" className="w-full" value={orderId} onChange={(v) => { setPicked(v); setQty({}); setRate({}); setTax({}) }} options={orderOptions} /></Field>
          <div className="space-y-1.5"><Label htmlFor="ci-date">Invoice date</Label><Input id="ci-date" type="date" required value={invoiceDate} onChange={(e) => setInvoiceDate(e.target.value)} /></div>
          <div className="space-y-1.5"><Label htmlFor="ci-due">Due date</Label><Input id="ci-due" type="date" min={invoiceDate} value={dueDate} onChange={(e) => setDueDate(e.target.value)} /><p className="text-xs text-muted-foreground">Empty: the customer's payment terms.</p></div>
        </div>
      </section>
      <section aria-labelledby="ci-lines" className="space-y-3 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
        <h2 id="ci-lines" className="text-base font-semibold">Lines</h2>
        <p className="text-sm text-muted-foreground">Delivered and not yet invoiced. Reduce a quantity to invoice part of it, or clear it to leave the line out.</p>
        {open.length === 0 && <p className="text-sm text-muted-foreground">{billing.isPending && orderId ? 'Loading' : 'Nothing is waiting to be invoiced for this order.'}</p>}
        {open.map((l) => (
          <div key={key(l)} className="grid grid-cols-2 items-center gap-3 rounded-dense border bg-background p-3 lg:grid-cols-[minmax(0,1fr)_8rem_8rem_11rem]">
            <div className="col-span-2 text-sm lg:col-span-1"><ProductCell name={l.product_name} sku={l.sku} />
              <div className="text-xs text-muted-foreground">{l.delivery_number}, line {l.line_no}: delivered {l.delivered}, invoiced {l.invoiced}, price {l.unit_price}</div></div>
            <Input aria-label={`Quantity ${l.delivery_number} line ${l.line_no}`} placeholder="Quantity" inputMode="decimal" pattern={QTY} value={value(l)} onChange={(e) => setQty((q) => ({ ...q, [key(l)]: e.target.value }))} />
            <Input aria-label={`Tax rate % ${l.delivery_number} line ${l.line_no}`} placeholder="Tax %" inputMode="decimal" pattern={RATE} value={rate[key(l)] ?? ''} onChange={(e) => { setTax((t) => ({ ...t, [key(l)]: noTax })); setRate((r) => ({ ...r, [key(l)]: e.target.value })) }} />
            <TaxSelect side="output" label={`Tax code ${l.delivery_number} line ${l.line_no}`} className="w-full min-w-0" value={tax[key(l)] ?? noTax} onChange={(t) => { setTax((x) => ({ ...x, [key(l)]: t })); setRate((r) => ({ ...r, [key(l)]: '' })) }} />
          </div>
        ))}
      </section>
      {save.error && <p role="alert" className="text-sm text-destructive">{save.error.message}</p>}
      <div className="sticky bottom-0 -mx-1 flex items-center justify-end gap-2 border-t bg-background px-1 py-3">
        <Button type="button" variant="outline" render={<Link to="/customer-invoices" />}>Cancel</Button>
        <Button type="submit" disabled={save.isPending || !orderId || lines.length === 0}>Save draft</Button>
      </div>
    </form>
  )
}
