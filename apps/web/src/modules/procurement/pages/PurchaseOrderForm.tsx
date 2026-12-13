import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useState, type FormEvent } from 'react'
import { Plus, Trash2 } from 'lucide-react'
import { Link, useNavigate, useParams } from 'react-router'
import { api } from '@/api/client'
import { allPages } from '@/api/all-pages'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { OptionSelect } from '@/components/controls'
import { CustomFieldInputs } from '@/components/custom-fields'
import { extensionsBody, useCustomFields, valuesFrom, type CustomValues } from '@/components/custom-fields-lib'
import { ErrorState, PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { noTax, pickOf, taxBody, type TaxPick } from '@/components/tax-pick'
import { TaxSelect } from '@/components/tax-select'
import { message } from '@/lib/errors'
import { CurrencySelect } from '@/components/currency-select'
import { RateField } from '@/components/rate-field'
import { useBaseCurrency } from '@/lib/currencies'

type Input_ = components['schemas']['PurchaseOrderInput']
type Row = { product_id: string; unit_id: string; quantity: string; unit_price: string; tax_rate: string; tax: TaxPick; ext: CustomValues; extOriginal?: unknown }
const blankRow: Row = { product_id: '', unit_id: '', quantity: '', unit_price: '', tax_rate: '', tax: noTax, ext: {} }

function useList<T>(key: string, load: () => Promise<{ data?: T[]; error?: { error: { message: string } }; response: Response }>) {
  return useQuery({
    queryKey: [key],
    queryFn: async () => {
      const { data, error, response } = await load()
      if (!response.ok || !data) throw new Error(message(response.status, error?.error?.message))
      return data
    },
  })
}

/** Creates a purchase order, or edits a draft when the route has an :id. */
export default function PurchaseOrderForm() {
  const { id } = useParams()
  const navigate = useNavigate()
  const qc = useQueryClient()
  const suppliers = useQuery({
    queryKey: ['suppliers', 'options'],
    queryFn: () => allPages((offset) => ok(api.GET('/suppliers', { params: { query: { active: true, limit: 200, offset, sort: 'name' } } }))),
  })
  const warehouses = useList('warehouses', () => api.GET('/warehouses'))
  // Inactive products too: a draft may still use one that was deactivated after it was written.
  const products = useQuery({
    queryKey: ['products', 'options'],
    queryFn: () => allPages((offset) => ok(api.GET('/products', { params: { query: { limit: 200, offset, sort: 'name' } } }))),
  })
  const conversions = useList('unit-conversions', () => api.GET('/unit-conversions'))

  const [supplierId, setSupplierId] = useState('')
  const [warehouseId, setWarehouseId] = useState('')
  const [currency, setCurrency] = useState('')
  const [rate, setRate] = useState('')
  const base = useBaseCurrency()
  const [expected, setExpected] = useState('')
  const [notes, setNotes] = useState('')
  const [rows, setRows] = useState<Row[]>([blankRow])
  const defs = useCustomFields('purchase_order')
  const lineDefs = useCustomFields('purchase_order_line')
  const [ext, setExt] = useState<CustomValues>({})
  // Set by anything the person changes (not by loading an existing draft); while set, closing or reloading the tab warns first.
  const [touched, setTouched] = useState(false)
  useEffect(() => {
    if (!touched) return
    const warn = (e: BeforeUnloadEvent) => e.preventDefault()
    window.addEventListener('beforeunload', warn)
    return () => window.removeEventListener('beforeunload', warn)
  }, [touched])

  const existing = useQuery({
    queryKey: ['purchase-order', id],
    enabled: !!id,
    queryFn: async () => {
      return ok(api.GET('/purchase-orders/{id}', { params: { path: { id: id! } } }))
    },
  })
  // Fill the form from the saved draft when it arrives (or is refetched). Done while rendering, React's way to copy fetched
  // data into state, rather than in an effect that renders twice.
  const [filledFrom, setFilledFrom] = useState<typeof existing.data>()
  if (existing.data && existing.data !== filledFrom) {
    const o = existing.data
    setFilledFrom(o)
    setSupplierId(o.supplier_id)
    setWarehouseId(o.warehouse_id)
    setCurrency(o.currency)
    setRate(o.currency === o.base_currency ? '' : o.exchange_rate)
    setExpected(o.expected_date ?? '')
    setNotes(o.notes ?? '')
    setRows(o.lines.map((l) => ({ product_id: l.product_id, unit_id: l.unit_id, quantity: l.quantity, unit_price: l.unit_price, tax_rate: l.tax_rate === '0' || l.tax_rate === '0.00' ? '' : l.tax_rate, tax: pickOf(l), ext: {}, extOriginal: l.extensions })))
  }

  // The custom field values wait for both the draft and the definitions (same render-time copy as above).
  const [extFrom, setExtFrom] = useState<unknown>()
  const [lineExtFrom, setLineExtFrom] = useState<unknown>()
  if (existing.data && lineDefs.data && lineExtFrom !== existing.data && filledFrom === existing.data) {
    setLineExtFrom(existing.data)
    setRows((rs) => rs.map((r, i) => ({ ...r, ext: valuesFrom(lineDefs.data, existing.data.lines[i]?.extensions) })))
  }
  if (existing.data && defs.data && extFrom !== existing.data) { setExtFrom(existing.data); setExt(valuesFrom(defs.data, existing.data.extensions)) }

  const activeProducts = products.data?.filter((p) => p.active) ?? []
  // The defaults (first supplier, warehouse, product) come from these lists, so saving waits for them.
  const optionsLoading = suppliers.isPending || warehouses.isPending || products.isPending || defs.isPending
  const optionsError = suppliers.error ?? warehouses.error ?? products.error ?? defs.error ?? lineDefs.error
  const save = useMutation({
    mutationFn: async () => {
      const body: Input_ = {
        supplier_id: supplierId || suppliers.data?.find((s) => s.active)?.id || '',
        warehouse_id: warehouseId || warehouses.data?.find((w) => w.active)?.id || '',
        currency: currency || null,
        exchange_rate: currency && currency !== base ? rate || null : null,
        expected_date: expected || null,
        notes: notes || null,
        extensions: extensionsBody(defs.data, ext, existing.data?.extensions),
        lines: rows.map((r) => ({
          product_id: r.product_id || activeProducts[0]?.id || '',
          unit_id: r.unit_id || null,
          quantity: r.quantity,
          unit_price: r.unit_price,
          tax_rate: r.tax.code || r.tax.group ? null : r.tax_rate || null,
          ...taxBody(r.tax),
          extensions: extensionsBody(lineDefs.data, r.ext, r.extOriginal),
        })),
      }
      const res = id
        ? await api.PUT('/purchase-orders/{id}', { params: { path: { id } }, body })
        : await api.POST('/purchase-orders', { body })
      if (!res.response.ok || !res.data) throw new Error(message(res.response.status, res.error?.error?.message))
      return res.data
    },
    onSuccess: async (po) => {
      setTouched(false)
      await qc.invalidateQueries({ queryKey: ['purchase-orders'] })
      await qc.invalidateQueries({ queryKey: ['purchase-order', po.id] })
      navigate(`/purchase-orders/${po.id}`)
    },
  })

  /** The product's own unit, then every unit that has a conversion into it. */
  const unitChoices = (productId: string) => {
    const p = activeProducts.find((x) => x.id === (productId || activeProducts[0]?.id))
    if (!p) return []
    const own = [{ id: p.unit_id, code: p.unit_code }]
    const others = (conversions.data ?? []).filter((c) => c.to_unit_id === p.unit_id).map((c) => ({ id: c.from_unit_id, code: c.from_code }))
    return [...own, ...others]
  }
  const setRow = (i: number, patch: Partial<Row>) => { setTouched(true); setRows((rs) => rs.map((r, j) => (j === i ? { ...r, ...patch } : r))) }
  const submit = (e: FormEvent) => {
    e.preventDefault()
    save.mutate()
  }

  const supplierOptions = (suppliers.data ?? []).filter((s) => s.active).map((s) => ({ value: s.id, label: `${s.name} (${s.code})` }))
  const warehouseOptions = (warehouses.data ?? []).filter((w) => w.active).map((w) => ({ value: w.id, label: `${w.name} (${w.code})` }))
  const productOptions = activeProducts.map((p) => ({ value: p.id, label: `${p.name} (${p.sku}, ${p.unit_code})` }))

  return (
    <form onSubmit={submit} onInput={() => setTouched(true)} className="space-y-6 pb-24">
      <PageHeader title={id ? 'Edit draft purchase order' : 'New purchase order'}
        description="Orders start as drafts. Someone other than you approves them before goods can be received." />
      {existing.error && <ErrorState error={existing.error} onRetry={() => existing.refetch()} />}

      <section aria-labelledby="po-details" className="space-y-4 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
        <h2 id="po-details" className="text-base font-semibold">Order details</h2>
        <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
          <div className="space-y-1.5 sm:col-span-2">
            <Label>Supplier</Label>
            <OptionSelect label="Supplier" className="w-full" value={supplierId || supplierOptions[0]?.value || ''} onChange={setSupplierId} options={supplierOptions} />
          </div>
          <div className="space-y-1.5 sm:col-span-2">
            <Label>Deliver to warehouse</Label>
            <OptionSelect label="Warehouse" className="w-full" value={warehouseId || warehouseOptions[0]?.value || ''} onChange={setWarehouseId} options={warehouseOptions} />
          </div>
          <div className="space-y-1.5">
            <Label htmlFor="po-cur">Currency</Label>
            <CurrencySelect id="po-cur" label="Currency" base={base} value={currency || base || ''} onChange={(c) => { setCurrency(c); setRate(''); setTouched(true) }} />
          </div>
          <RateField currency={currency || base || ''} base={base} value={rate} onChange={(v) => { setRate(v); setTouched(true) }} id="po-rate" />
          <div className="space-y-1.5">
            <Label htmlFor="po-exp">Expected by</Label>
            <Input id="po-exp" type="date" value={expected} onChange={(e) => setExpected(e.target.value)} />
          </div>
          <div className="space-y-1.5 sm:col-span-2">
            <Label htmlFor="po-notes">Notes</Label>
            <Input id="po-notes" value={notes} maxLength={1000} placeholder="Anything the approver or receiver should know" onChange={(e) => setNotes(e.target.value)} />
          </div>
        </div>
        <CustomFieldInputs defs={defs.data} values={ext} onChange={(v) => { setTouched(true); setExt(v) }} />
      </section>

      <section aria-labelledby="po-items" className="space-y-3 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
        <div className="flex items-center justify-between gap-3">
          <h2 id="po-items" className="text-base font-semibold">Items</h2>
          <Button type="button" variant="outline" size="sm" onClick={() => { setTouched(true); setRows((rs) => [...rs, blankRow]) }}><Plus className="size-4" aria-hidden />Add line</Button>
        </div>
        <div className="hidden grid-cols-[2rem_minmax(0,1fr)_6rem_7rem_8rem_5.5rem_2.25rem] gap-3 px-1 text-xs text-muted-foreground lg:grid" aria-hidden>
          <span>#</span><span>Product</span><span>Unit</span><span>Quantity</span><span>Unit price</span><span>Tax %</span><span />
        </div>
        {rows.map((r, i) => (
          <div key={i} className="grid grid-cols-2 items-center gap-3 rounded-dense border bg-background p-3 transition-colors hover:border-ring/50 focus-within:border-ring lg:grid-cols-[2rem_minmax(0,1fr)_6rem_7rem_8rem_5.5rem_2.25rem] lg:border-0 lg:bg-transparent lg:p-0 lg:hover:border-0">
            <span className="hidden text-sm tabular-nums text-muted-foreground lg:block">{i + 1}</span>
            <div className="col-span-2 lg:col-span-1">
              <OptionSelect label={`Product ${i + 1}`} className="w-full" value={r.product_id || productOptions[0]?.value || ''} onChange={(v) => setRow(i, { product_id: v, unit_id: '' })} options={productOptions} />
            </div>
            <OptionSelect label={`Unit ${i + 1}`} className="w-full min-w-0" value={r.unit_id || unitChoices(r.product_id)[0]?.id || ''} onChange={(v) => setRow(i, { unit_id: v })} options={unitChoices(r.product_id).map((u) => ({ value: u.id, label: u.code }))} />
            <Input aria-label={`Quantity ${i + 1}`} placeholder="Quantity" inputMode="decimal" pattern="[0-9]+(\.[0-9]{1,4})?" required value={r.quantity} onChange={(e) => setRow(i, { quantity: e.target.value })} />
            <Input aria-label={`Unit price ${i + 1}`} placeholder="Unit price" inputMode="decimal" pattern="[0-9]+(\.[0-9]{1,4})?" required value={r.unit_price} onChange={(e) => setRow(i, { unit_price: e.target.value })} />
            <Input aria-label={`Tax % ${i + 1}`} placeholder="Tax %" inputMode="decimal" pattern="[0-9]{1,3}(\.[0-9]{1,2})?" value={r.tax_rate} onChange={(e) => setRow(i, { tax_rate: e.target.value })} />
            <Button type="button" variant="ghost" size="icon" aria-label={`Remove line ${i + 1}`} disabled={rows.length === 1} onClick={() => { setTouched(true); setRows((rs) => rs.filter((_, j) => j !== i)) }}><Trash2 className="size-4" aria-hidden /></Button>
            <div className="col-span-2 grid gap-3 sm:grid-cols-2 lg:col-span-full lg:col-start-2">
              <TaxSelect side="input" label={`Tax code ${i + 1}`} value={r.tax} onChange={(t) => setRow(i, { tax: t, tax_rate: '' })} />
              <CustomFieldInputs defs={lineDefs.data} idPrefix={`line${i + 1}`} values={r.ext} onChange={(v) => setRow(i, { ext: v })} />
            </div>
          </div>
        ))}
        <p className="text-xs text-muted-foreground">Prices and tax are calculated exactly by the server when you save. Pick a tax code or group per line, or type an ad-hoc Tax %. Purchase prices exclude tax.</p>
      </section>

      {save.error && <p role="alert" className="text-sm text-destructive">{save.error.message}</p>}
      {optionsError && <p role="alert" className="text-sm text-destructive">Could not load suppliers, warehouses or products. Reload the page to try again.</p>}
      <div className="sticky bottom-0 -mx-1 flex items-center justify-end gap-2 border-t bg-background/95 px-1 py-3 backdrop-blur">
        <Button type="button" variant="outline" render={<Link to={id ? `/purchase-orders/${id}` : '/purchase-orders'} />}>Cancel</Button>
        <Button type="submit" disabled={save.isPending || optionsLoading || !!optionsError}>{id ? 'Save draft' : 'Create draft'}</Button>
      </div>
    </form>
  )
}
