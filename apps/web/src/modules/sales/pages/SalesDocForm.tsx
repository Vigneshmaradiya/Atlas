import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useState, type FormEvent } from 'react'
import { Plus, Trash2 } from 'lucide-react'
import { Link, useNavigate, useParams } from 'react-router'
import { api } from '@/api/client'
import { allPages } from '@/api/all-pages'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { OptionSelect } from '@/components/controls'
import { PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { noTax, pickOf, taxBody, type TaxPick } from '@/components/tax-pick'
import { TaxSelect } from '@/components/tax-select'
import { message } from '@/lib/errors'
import { CurrencySelect } from '@/components/currency-select'
import { RateField } from '@/components/rate-field'
import { useBaseCurrency } from '@/lib/currencies'

type Kind = 'quotation' | 'order'
type Row = { product_id: string; quantity: string; unit_price: string; tax: TaxPick }
const blankRow: Row = { product_id: '', quantity: '', unit_price: '', tax: noTax }
type Existing = components['schemas']['Quotation'] | components['schemas']['Order']

const WORDS = {
  quotation: { path: '/quotations', one: 'quotation', title: 'quotation', description: 'An offer to a customer. Once it is sent it is frozen; the customer accepts or rejects it.' },
  order: { path: '/sales-orders', one: 'sales order', title: 'sales order', description: 'A commitment to deliver. Edit freely while it is a draft; confirming checks the customer\'s credit limit.' },
} as const

/** One form for both quotations and sales orders: same customer, warehouse, currency and lines. Draft only. */
export default function SalesDocForm({ kind }: { kind: Kind }) {
  const w = WORDS[kind]
  const { id } = useParams()
  const navigate = useNavigate()
  const qc = useQueryClient()
  const customers = useQuery({ queryKey: ['customers', 'options'], queryFn: () => allPages((o) => ok(api.GET('/customers', { params: { query: { limit: 200, offset: o, active: true } } }))) })
  const warehouses = useQuery({ queryKey: ['warehouses'], queryFn: () => ok(api.GET('/warehouses')) })
  const products = useQuery({ queryKey: ['products', 'options'], queryFn: () => allPages((o) => ok(api.GET('/products', { params: { query: { limit: 200, offset: o, sort: 'name' } } }))) })
  const existing = useQuery({
    queryKey: [kind, id],
    enabled: !!id,
    queryFn: (): Promise<Existing> => kind === 'quotation'
      ? ok(api.GET('/quotations/{id}', { params: { path: { id: id! } } }))
      : ok(api.GET('/sales-orders/{id}', { params: { path: { id: id! } } })),
  })

  const activeWh = (warehouses.data ?? []).filter((x) => x.active)
  const activeProducts = products.data?.filter((p) => p.active) ?? []
  const [customerId, setCustomerId] = useState('')
  const [warehouseId, setWarehouseId] = useState('')
  const [currency, setCurrency] = useState('')
  const [rate, setRate] = useState('')
  const base = useBaseCurrency()
  const [date, setDate] = useState('') // valid until (quotation) or delivery date (order)
  const [notes, setNotes] = useState('')
  const [reserve, setReserve] = useState(false)
  const [rows, setRows] = useState<Row[]>([blankRow])
  const [touched, setTouched] = useState(false)
  const [loaded, setLoaded] = useState(false)
  useEffect(() => {
    const e = existing.data
    if (!e || loaded) return
    setCustomerId(e.customer_id); setWarehouseId(e.warehouse_id); setCurrency(e.currency); setRate(e.currency === e.base_currency ? '' : e.exchange_rate); setNotes(e.notes ?? '')
    setDate(('valid_until' in e ? e.valid_until : 'delivery_date' in e ? e.delivery_date : '') ?? '')
    if ('reserve_stock' in e) setReserve(e.reserve_stock)
    setRows(e.lines.map((l) => ({ product_id: l.product_id, quantity: l.quantity, unit_price: l.unit_price, tax: pickOf(l) })))
    setLoaded(true)
  }, [existing.data, loaded])
  useEffect(() => {
    if (!touched) return
    const warn = (e: BeforeUnloadEvent) => e.preventDefault()
    window.addEventListener('beforeunload', warn)
    return () => window.removeEventListener('beforeunload', warn)
  }, [touched])

  const customer = customerId || customers.data?.[0]?.id || ''
  const warehouse = warehouseId || activeWh[0]?.id || ''
  const setRow = (i: number, patch: Partial<Row>) => { setTouched(true); setRows((rs) => rs.map((r, j) => (j === i ? { ...r, ...patch } : r))) }
  const lines = () => rows.map((r) => ({ product_id: r.product_id || activeProducts[0]?.id || '', quantity: r.quantity, unit_price: r.unit_price, ...taxBody(r.tax) }))

  const save = useMutation({
    mutationFn: async () => {
      const common = { customer_id: customer, warehouse_id: warehouse, currency: currency || null, exchange_rate: currency && currency !== base ? rate || null : null, notes: notes || null, lines: lines() }
      const res = kind === 'quotation'
        ? await (id ? api.PUT('/quotations/{id}', { params: { path: { id } }, body: { ...common, valid_until: date || null } }) : api.POST('/quotations', { body: { ...common, valid_until: date || null } }))
        : await (id ? api.PUT('/sales-orders/{id}', { params: { path: { id } }, body: { ...common, delivery_date: date || null, reserve_stock: reserve } }) : api.POST('/sales-orders', { body: { ...common, delivery_date: date || null, reserve_stock: reserve } }))
      if (!res.response.ok || !res.data) throw new Error(message(res.response.status, res.error?.error?.message))
      return res.data
    },
    onSuccess: async (d) => {
      setTouched(false)
      await qc.invalidateQueries({ queryKey: [kind === 'quotation' ? 'quotations' : 'sales-orders'] })
      await qc.invalidateQueries({ queryKey: [kind, d.id] })
      navigate(`${w.path}/${d.id}`)
    },
  })
  const submit = (e: FormEvent) => { e.preventDefault(); save.mutate() }
  const productOptions = activeProducts.map((p) => ({ value: p.id, label: `${p.name} (${p.sku}, ${p.unit_code})` }))
  const loading = customers.isPending || warehouses.isPending || products.isPending || (!!id && !loaded)
  const failed = customers.error ?? warehouses.error ?? products.error ?? existing.error
  const total = rows.reduce((sum, r) => sum + (Number(r.quantity) || 0) * (Number(r.unit_price) || 0), 0)

  return (
    <form onSubmit={submit} onInput={() => setTouched(true)} className="space-y-6 pb-24">
      <PageHeader title={`${id ? 'Edit' : 'New'} ${w.title}`} description={w.description} />
      <section aria-labelledby="sd-details" className="space-y-4 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
        <h2 id="sd-details" className="text-base font-semibold">Details</h2>
        <div className="grid gap-4 sm:grid-cols-2">
          <div className="space-y-1.5">
            <Label>Customer</Label>
            <OptionSelect label="Customer" className="w-full" value={customer} onChange={(v) => { setCustomerId(v); setTouched(true) }} options={(customers.data ?? []).map((c) => ({ value: c.id, label: `${c.name} (${c.code})` }))} />
          </div>
          <div className="space-y-1.5">
            <Label>Ship from warehouse</Label>
            <OptionSelect label="Ship from warehouse" className="w-full" value={warehouse} onChange={(v) => { setWarehouseId(v); setTouched(true) }} options={activeWh.map((x) => ({ value: x.id, label: `${x.name} (${x.code})` }))} />
          </div>
          <div className="space-y-1.5">
            <Label htmlFor="sd-currency">Currency</Label>
            <CurrencySelect id="sd-currency" label="Currency" base={base} value={currency || base || ''} onChange={(c) => { setCurrency(c); setRate(''); setTouched(true) }} />
          </div>
          <RateField currency={currency || base || ''} base={base} value={rate} onChange={(v) => { setRate(v); setTouched(true) }} id="sd-rate" />
          <div className="space-y-1.5">
            <Label htmlFor="sd-date">{kind === 'quotation' ? 'Valid until' : 'Delivery date'}</Label>
            <Input id="sd-date" type="date" value={date} onChange={(e) => setDate(e.target.value)} />
          </div>
          <div className="space-y-1.5 sm:col-span-2">
            <Label htmlFor="sd-notes">Notes</Label>
            <Input id="sd-notes" value={notes} maxLength={1000} onChange={(e) => setNotes(e.target.value)} />
          </div>
          {kind === 'order' && (
            <label className="flex items-center gap-2 text-sm sm:col-span-2">
              <input type="checkbox" checked={reserve} onChange={(e) => { setReserve(e.target.checked); setTouched(true) }} />
              Reserve the stock when the order is confirmed
            </label>
          )}
        </div>
      </section>
      <section aria-labelledby="sd-items" className="space-y-3 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
        <div className="flex items-center justify-between gap-3">
          <h2 id="sd-items" className="text-base font-semibold">Items</h2>
          <Button type="button" variant="outline" size="sm" onClick={() => { setTouched(true); setRows((rs) => [...rs, blankRow]) }}><Plus className="size-4" aria-hidden />Add line</Button>
        </div>
        {rows.map((r, i) => (
          <div key={i} className="grid grid-cols-2 items-center gap-3 rounded-dense border bg-background p-3 lg:grid-cols-[2rem_minmax(0,1fr)_8rem_8rem_11rem_2.25rem] lg:border-0 lg:bg-transparent lg:p-0">
            <span className="hidden text-sm tabular-nums text-muted-foreground lg:block">{i + 1}</span>
            <div className="col-span-2 lg:col-span-1">
              <OptionSelect label={`Product ${i + 1}`} className="w-full" value={r.product_id || productOptions[0]?.value || ''} onChange={(v) => setRow(i, { product_id: v })} options={productOptions} />
            </div>
            <Input aria-label={`Quantity ${i + 1}`} placeholder="Quantity" inputMode="decimal" pattern="[0-9]+(\.[0-9]{1,4})?" required value={r.quantity} onChange={(e) => setRow(i, { quantity: e.target.value })} />
            <Input aria-label={`Unit price ${i + 1}`} placeholder="Unit price" inputMode="decimal" pattern="[0-9]+(\.[0-9]{1,4})?" required value={r.unit_price} onChange={(e) => setRow(i, { unit_price: e.target.value })} />
            <TaxSelect side="output" label={`Tax ${i + 1}`} className="w-full min-w-0" value={r.tax} onChange={(t) => setRow(i, { tax: t })} />
            <Button type="button" variant="ghost" size="icon" aria-label={`Remove line ${i + 1}`} disabled={rows.length === 1} onClick={() => { setTouched(true); setRows((rs) => rs.filter((_, j) => j !== i)) }}><Trash2 className="size-4" aria-hidden /></Button>
          </div>
        ))}
        {/* An estimate while typing: the server computes the real total (each line rounded to 2 places). */}
        <p className="text-xs text-muted-foreground">Quantities are in the product's own unit. Estimated total {total.toFixed(2)} {currency || base} before tax. Pick a tax code or group per line; the server computes the tax (inclusive codes treat the price as gross), or the product's default applies.</p>
      </section>
      {save.error && <p role="alert" className="text-sm text-destructive">{save.error.message}</p>}
      {failed && <p role="alert" className="text-sm text-destructive">Could not load the form. Reload the page to try again.</p>}
      <div className="sticky bottom-0 -mx-1 flex items-center justify-end gap-2 border-t bg-background/95 px-1 py-3 backdrop-blur">
        <Button type="button" variant="outline" render={<Link to={id ? `${w.path}/${id}` : w.path} />}>Cancel</Button>
        <Button type="submit" disabled={save.isPending || loading || !!failed || !customer || !warehouse}>{id ? 'Save changes' : `Create ${w.one}`}</Button>
      </div>
    </form>
  )
}
