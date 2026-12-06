import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useState, type FormEvent } from 'react'
import { useNavigate, useParams } from 'react-router'
import { api } from '@/api/client'
import type { components } from '@/api/schema'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { message } from '@/lib/errors'

type Input_ = components['schemas']['PurchaseOrderInput']
type Row = { product_id: string; unit_id: string; quantity: string; unit_price: string; tax_rate: string }
const blankRow: Row = { product_id: '', unit_id: '', quantity: '', unit_price: '', tax_rate: '' }
const select = 'h-8 rounded-lg border bg-transparent px-2.5 text-sm'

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
  const suppliers = useList('suppliers', () => api.GET('/suppliers'))
  const warehouses = useList('warehouses', () => api.GET('/warehouses'))
  const products = useList('products', () => api.GET('/products'))
  const conversions = useList('unit-conversions', () => api.GET('/unit-conversions'))

  const [supplierId, setSupplierId] = useState('')
  const [warehouseId, setWarehouseId] = useState('')
  const [currency, setCurrency] = useState('INR')
  const [expected, setExpected] = useState('')
  const [notes, setNotes] = useState('')
  const [rows, setRows] = useState<Row[]>([blankRow])

  const existing = useQuery({
    queryKey: ['purchase-order', id],
    enabled: !!id,
    queryFn: async () => {
      const { data, error, response } = await api.GET('/purchase-orders/{id}', { params: { path: { id: id! } } })
      if (!response.ok || !data) throw new Error(message(response.status, error?.error?.message))
      return data
    },
  })
  useEffect(() => {
    const o = existing.data
    if (!o) return
    setSupplierId(o.supplier_id)
    setWarehouseId(o.warehouse_id)
    setCurrency(o.currency)
    setExpected(o.expected_date ?? '')
    setNotes(o.notes ?? '')
    setRows(o.lines.map((l) => ({ product_id: l.product_id, unit_id: l.unit_id, quantity: l.quantity, unit_price: l.unit_price, tax_rate: l.tax_rate === '0' || l.tax_rate === '0.00' ? '' : l.tax_rate })))
  }, [existing.data])

  const activeProducts = products.data?.filter((p) => p.active) ?? []
  const save = useMutation({
    mutationFn: async () => {
      const body: Input_ = {
        supplier_id: supplierId || suppliers.data?.find((s) => s.active)?.id || '',
        warehouse_id: warehouseId || warehouses.data?.find((w) => w.active)?.id || '',
        currency,
        expected_date: expected || null,
        notes: notes || null,
        lines: rows.map((r) => ({
          product_id: r.product_id || activeProducts[0]?.id || '',
          unit_id: r.unit_id || null,
          quantity: r.quantity,
          unit_price: r.unit_price,
          tax_rate: r.tax_rate || null,
        })),
      }
      const res = id
        ? await api.PUT('/purchase-orders/{id}', { params: { path: { id } }, body })
        : await api.POST('/purchase-orders', { body })
      if (!res.response.ok || !res.data) throw new Error(message(res.response.status, res.error?.error?.message))
      return res.data
    },
    onSuccess: async (po) => {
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
  const setRow = (i: number, patch: Partial<Row>) => setRows((rs) => rs.map((r, j) => (j === i ? { ...r, ...patch } : r)))
  const submit = (e: FormEvent) => {
    e.preventDefault()
    save.mutate()
  }

  return (
    <form onSubmit={submit} className="max-w-3xl space-y-6">
      <h1 className="text-xl font-semibold">{id ? 'Edit draft purchase order' : 'New purchase order'}</h1>
      {existing.error && <p className="text-red-600">{existing.error.message}</p>}

      <div className="flex flex-wrap gap-4">
        <div className="space-y-1.5">
          <Label htmlFor="po-supplier">Supplier</Label>
          <select id="po-supplier" className={select} value={supplierId || suppliers.data?.find((s) => s.active)?.id || ''} onChange={(e) => setSupplierId(e.target.value)}>
            {suppliers.data?.filter((s) => s.active).map((s) => <option key={s.id} value={s.id}>{s.code} — {s.name}</option>)}
          </select>
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="po-wh">Warehouse</Label>
          <select id="po-wh" className={select} value={warehouseId || warehouses.data?.find((w) => w.active)?.id || ''} onChange={(e) => setWarehouseId(e.target.value)}>
            {warehouses.data?.filter((w) => w.active).map((w) => <option key={w.id} value={w.id}>{w.code} — {w.name}</option>)}
          </select>
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="po-cur">Currency</Label>
          <Input id="po-cur" className="w-20" value={currency} maxLength={3} onChange={(e) => setCurrency(e.target.value.toUpperCase())} />
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="po-exp">Expected date</Label>
          <Input id="po-exp" type="date" value={expected} onChange={(e) => setExpected(e.target.value)} />
        </div>
      </div>
      <div className="space-y-1.5">
        <Label htmlFor="po-notes">Notes</Label>
        <Input id="po-notes" value={notes} maxLength={1000} onChange={(e) => setNotes(e.target.value)} />
      </div>

      <div className="space-y-2">
        <Label>Lines</Label>
        {rows.map((r, i) => (
          <div key={i} className="flex items-center gap-2">
            <select aria-label={`Product ${i + 1}`} className={select} value={r.product_id || activeProducts[0]?.id || ''} onChange={(e) => setRow(i, { product_id: e.target.value, unit_id: '' })}>
              {activeProducts.map((p) => <option key={p.id} value={p.id}>{p.sku} — {p.name} ({p.unit_code})</option>)}
            </select>
            <select aria-label={`Unit ${i + 1}`} className={select} value={r.unit_id || unitChoices(r.product_id)[0]?.id || ''} onChange={(e) => setRow(i, { unit_id: e.target.value })}>
              {unitChoices(r.product_id).map((u) => <option key={u.id} value={u.id}>{u.code}</option>)}
            </select>
            <Input aria-label={`Quantity ${i + 1}`} className="w-28" placeholder="Quantity" inputMode="decimal" pattern="[0-9]+(\.[0-9]{1,4})?" required value={r.quantity} onChange={(e) => setRow(i, { quantity: e.target.value })} />
            <Input aria-label={`Unit price ${i + 1}`} className="w-28" placeholder="Unit price" inputMode="decimal" pattern="[0-9]+(\.[0-9]{1,4})?" required value={r.unit_price} onChange={(e) => setRow(i, { unit_price: e.target.value })} />
            <Input aria-label={`Tax % ${i + 1}`} className="w-20" placeholder="Tax %" inputMode="decimal" pattern="[0-9]{1,3}(\.[0-9]{1,2})?" value={r.tax_rate} onChange={(e) => setRow(i, { tax_rate: e.target.value })} />
            <Button type="button" variant="outline" size="sm" disabled={rows.length === 1} onClick={() => setRows((rs) => rs.filter((_, j) => j !== i))}>Remove</Button>
          </div>
        ))}
        <Button type="button" variant="outline" size="sm" onClick={() => setRows((rs) => [...rs, blankRow])}>Add line</Button>
      </div>

      {save.error && <p className="text-sm text-red-600">{save.error.message}</p>}
      <Button type="submit" disabled={save.isPending}>{id ? 'Save draft' : 'Create draft'}</Button>
    </form>
  )
}
