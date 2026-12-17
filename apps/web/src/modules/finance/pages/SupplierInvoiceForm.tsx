import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { Link, useNavigate } from 'react-router'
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

const AMOUNT = '[0-9]+(\\.[0-9]{1,4})?'
const today = () => new Date().toISOString().slice(0, 10)

/** Enters a draft invoice against an approved purchase order. It is checked and posted afterwards, by someone else. */
export default function SupplierInvoiceForm() {
  const navigate = useNavigate()
  const qc = useQueryClient()
  const orders = useQuery({ queryKey: ['purchase-orders', 'invoiceable'], queryFn: () => ok(api.GET('/purchase-orders', { params: { query: { limit: 200 } } })) })
  const options = (orders.data?.items ?? [])
    .filter((o) => ['approved', 'partially_received', 'received'].includes(o.status))
    .map((o) => ({ value: o.id, label: `${o.number} ${o.supplier_name}` }))
  const [picked, setPicked] = useState('')
  const poId = picked || options[0]?.value || ''
  const po = useQuery({ queryKey: ['purchase-order', poId], enabled: !!poId, queryFn: () => ok(api.GET('/purchase-orders/{id}', { params: { path: { id: poId } } })) })
  const [number, setNumber] = useState('')
  const [invoiceDate, setInvoiceDate] = useState(today)
  const [dueDate, setDueDate] = useState(today)
  const [qty, setQty] = useState<Record<number, string>>({})
  const [price, setPrice] = useState<Record<number, string>>({})
  const [tax, setTax] = useState<Record<number, TaxPick>>({})
  const lines = (po.data?.lines ?? []).filter((l) => Number(qty[l.line_no] || 0) > 0)

  const save = useMutation({
    mutationFn: () => ok(api.POST('/supplier-invoices', { body: {
      purchase_order_id: poId, supplier_invoice_number: number, invoice_date: invoiceDate, due_date: dueDate,
      lines: lines.map((l) => ({ po_line_no: l.line_no, quantity: qty[l.line_no], unit_price: price[l.line_no] || l.unit_price, ...taxBody(tax[l.line_no] ?? noTax) })),
    } })),
    onSuccess: async (i) => { await qc.invalidateQueries({ queryKey: ['supplier-invoices'] }); navigate(`/supplier-invoices/${i.header.id}`) },
  })
  const submit = (e: FormEvent) => { e.preventDefault(); save.mutate() }

  return (
    <form onSubmit={submit} className="space-y-6 pb-24">
      <PageHeader title="New supplier invoice" description="Saved as a draft. Posting runs the three-way match against the order and receipts. Tax comes from the order line, or pick an input tax code or group on a line. Coded tax is booked to its input tax account when the invoice is posted." />
      <section aria-labelledby="si-details" className="space-y-4 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
        <h2 id="si-details" className="text-base font-semibold">Details</h2>
        <div className="grid gap-4 sm:grid-cols-2">
          <Field label="Purchase order"><OptionSelect label="Purchase order" className="w-full" value={poId} onChange={(v) => { setPicked(v); setQty({}); setPrice({}); setTax({}) }} options={options} /></Field>
          <div className="space-y-1.5"><Label htmlFor="si-number">Supplier invoice number</Label><Input id="si-number" required maxLength={50} value={number} onChange={(e) => setNumber(e.target.value)} /></div>
          <div className="space-y-1.5"><Label htmlFor="si-date">Invoice date</Label><Input id="si-date" type="date" required value={invoiceDate} onChange={(e) => setInvoiceDate(e.target.value)} /></div>
          <div className="space-y-1.5"><Label htmlFor="si-due">Due date</Label><Input id="si-due" type="date" required min={invoiceDate} value={dueDate} onChange={(e) => setDueDate(e.target.value)} /></div>
        </div>
      </section>
      <section aria-labelledby="si-lines" className="space-y-3 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
        <h2 id="si-lines" className="text-base font-semibold">Lines</h2>
        <p className="text-sm text-muted-foreground">Fill in the quantity for each order line the invoice covers. Leave the others empty.</p>
        {(po.data?.lines ?? []).map((l) => (
          <div key={l.line_no} className="grid grid-cols-2 items-center gap-3 rounded-dense border bg-background p-3 lg:grid-cols-[minmax(0,1fr)_8rem_9rem_9rem_11rem]">
            <div className="col-span-2 text-sm lg:col-span-1"><ProductCell name={l.product_name} sku={l.sku} />
              <div className="text-xs text-muted-foreground">Ordered {l.quantity} {l.unit_code}, received {l.received_quantity} {l.base_unit_code}, price {l.unit_price}</div></div>
            <span className="hidden text-sm text-muted-foreground lg:block">Line {l.line_no}</span>
            <Input aria-label={`Quantity line ${l.line_no}`} placeholder="Quantity" inputMode="decimal" pattern={AMOUNT} value={qty[l.line_no] ?? ''} onChange={(e) => setQty((q) => ({ ...q, [l.line_no]: e.target.value }))} />
            <Input aria-label={`Unit price line ${l.line_no}`} placeholder={l.unit_price} inputMode="decimal" pattern={AMOUNT} value={price[l.line_no] ?? ''} onChange={(e) => setPrice((p) => ({ ...p, [l.line_no]: e.target.value }))} />
            <TaxSelect side="input" label={`Tax code line ${l.line_no}`} className="w-full min-w-0" value={tax[l.line_no] ?? noTax} onChange={(t) => setTax((x) => ({ ...x, [l.line_no]: t }))} />
          </div>
        ))}
      </section>
      {save.error && <p role="alert" className="text-sm text-destructive">{save.error.message}</p>}
      <div className="sticky bottom-0 -mx-1 flex items-center justify-end gap-2 border-t bg-panel px-1 py-3">
        <Button type="button" variant="outline" render={<Link to="/supplier-invoices" />}>Cancel</Button>
        <Button type="submit" disabled={save.isPending || !poId || lines.length === 0}>Save draft</Button>
      </div>
    </form>
  )
}
