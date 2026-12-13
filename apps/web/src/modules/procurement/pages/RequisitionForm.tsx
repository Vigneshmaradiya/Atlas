import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useState, type FormEvent } from 'react'
import { Plus, Trash2 } from 'lucide-react'
import { Link, useNavigate, useParams } from 'react-router'
import { api } from '@/api/client'
import { allPages } from '@/api/all-pages'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { OptionSelect } from '@/components/controls'
import { ErrorState, PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { message } from '@/lib/errors'

type Body = components['schemas']['RequisitionInput']
type Row = { product_id: string; quantity: string; notes: string }
const blankRow: Row = { product_id: '', quantity: '', notes: '' }

/** Creates a requisition, or edits a draft when the route has an :id. */
export default function RequisitionForm() {
  const { id } = useParams()
  const navigate = useNavigate()
  const qc = useQueryClient()
  const warehouses = useQuery({ queryKey: ['warehouses'], queryFn: () => ok(api.GET('/warehouses')) })
  const products = useQuery({
    queryKey: ['products', 'options'],
    queryFn: () => allPages((offset) => ok(api.GET('/products', { params: { query: { limit: 200, offset, sort: 'name' } } }))),
  })
  const [warehouseId, setWarehouseId] = useState('')
  const [needed, setNeeded] = useState('')
  const [reason, setReason] = useState('')
  const [estimate, setEstimate] = useState('')
  const [rows, setRows] = useState<Row[]>([blankRow])
  const [touched, setTouched] = useState(false)
  useEffect(() => {
    if (!touched) return
    const warn = (e: BeforeUnloadEvent) => e.preventDefault()
    window.addEventListener('beforeunload', warn)
    return () => window.removeEventListener('beforeunload', warn)
  }, [touched])

  const existing = useQuery({
    queryKey: ['requisition', id],
    enabled: !!id,
    queryFn: () => ok(api.GET('/purchase-requisitions/{id}', { params: { path: { id: id! } } })),
  })
  // Copy the saved draft into the form once, while rendering (React's way to derive state from fetched data).
  const [filledFrom, setFilledFrom] = useState<typeof existing.data>()
  if (existing.data && existing.data !== filledFrom) {
    const r = existing.data
    setFilledFrom(r)
    setWarehouseId(r.warehouse_id)
    setNeeded(r.needed_by ?? '')
    setReason(r.reason ?? '')
    setEstimate(r.estimated_amount ?? '')
    setRows(r.lines.map((l) => ({ product_id: l.product_id, quantity: l.quantity, notes: l.notes ?? '' })))
  }

  const activeProducts = products.data?.filter((p) => p.active) ?? []
  const optionsLoading = warehouses.isPending || products.isPending
  const optionsError = warehouses.error ?? products.error
  const save = useMutation({
    mutationFn: async () => {
      const body: Body = {
        warehouse_id: warehouseId || warehouses.data?.find((w) => w.active)?.id || '',
        needed_by: needed || null,
        reason: reason || null,
        estimated_amount: estimate.trim() || null,
        lines: rows.map((r) => ({ product_id: r.product_id || activeProducts[0]?.id || '', quantity: r.quantity, notes: r.notes || null })),
      }
      const res = id
        ? await api.PUT('/purchase-requisitions/{id}', { params: { path: { id } }, body })
        : await api.POST('/purchase-requisitions', { body })
      if (!res.response.ok || !res.data) throw new Error(message(res.response.status, res.error?.error?.message))
      return res.data
    },
    onSuccess: async (r) => {
      setTouched(false)
      await qc.invalidateQueries({ queryKey: ['requisitions'] })
      await qc.invalidateQueries({ queryKey: ['requisition', r.id] })
      navigate(`/requisitions/${r.id}`)
    },
  })
  const setRow = (i: number, patch: Partial<Row>) => { setTouched(true); setRows((rs) => rs.map((r, j) => (j === i ? { ...r, ...patch } : r))) }
  const submit = (e: FormEvent) => { e.preventDefault(); save.mutate() }
  const warehouseOptions = (warehouses.data ?? []).filter((w) => w.active).map((w) => ({ value: w.id, label: `${w.name} (${w.code})` }))
  const productOptions = activeProducts.map((p) => ({ value: p.id, label: `${p.name} (${p.sku}, ${p.unit_code})` }))

  return (
    <form onSubmit={submit} onInput={() => setTouched(true)} className="space-y-6 pb-24">
      <PageHeader title={id ? 'Edit draft requisition' : 'New requisition'}
        description="Say what you need and where. Someone other than you approves it, then a buyer turns it into a purchase order." />
      {existing.error && <ErrorState error={existing.error} onRetry={() => existing.refetch()} />}

      <section aria-labelledby="pr-details" className="space-y-4 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
        <h2 id="pr-details" className="text-base font-semibold">Request details</h2>
        <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
          <div className="space-y-1.5 sm:col-span-2">
            <Label>Deliver to warehouse</Label>
            <OptionSelect label="Warehouse" className="w-full" value={warehouseId || warehouseOptions[0]?.value || ''} onChange={setWarehouseId} options={warehouseOptions} />
          </div>
          <div className="space-y-1.5">
            <Label htmlFor="pr-needed">Needed by</Label>
            <Input id="pr-needed" type="date" value={needed} onChange={(e) => setNeeded(e.target.value)} />
          </div>
          <div className="space-y-1.5">
            <Label htmlFor="pr-estimate">Estimated amount</Label>
            <Input id="pr-estimate" inputMode="decimal" pattern="[0-9]+(\.[0-9]{1,2})?" placeholder="Optional" value={estimate} onChange={(e) => setEstimate(e.target.value)} />
          </div>
          <div className="space-y-1.5 sm:col-span-4">
            <Label htmlFor="pr-reason">Reason</Label>
            <Input id="pr-reason" value={reason} maxLength={500} placeholder="Why it is needed" onChange={(e) => setReason(e.target.value)} />
          </div>
        </div>
      </section>

      <section aria-labelledby="pr-items" className="space-y-3 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
        <div className="flex items-center justify-between gap-3">
          <h2 id="pr-items" className="text-base font-semibold">Items</h2>
          <Button type="button" variant="outline" size="sm" onClick={() => { setTouched(true); setRows((rs) => [...rs, blankRow]) }}><Plus className="size-4" aria-hidden />Add line</Button>
        </div>
        {rows.map((r, i) => (
          <div key={i} className="grid grid-cols-2 items-center gap-3 rounded-dense border bg-background p-3 lg:grid-cols-[2rem_minmax(0,1fr)_8rem_minmax(0,14rem)_2.25rem] lg:border-0 lg:bg-transparent lg:p-0">
            <span className="hidden text-sm tabular-nums text-muted-foreground lg:block">{i + 1}</span>
            <div className="col-span-2 lg:col-span-1">
              <OptionSelect label={`Product ${i + 1}`} className="w-full" value={r.product_id || productOptions[0]?.value || ''} onChange={(v) => setRow(i, { product_id: v })} options={productOptions} />
            </div>
            <Input aria-label={`Quantity ${i + 1}`} placeholder="Quantity" inputMode="decimal" pattern="[0-9]+(\.[0-9]{1,4})?" required value={r.quantity} onChange={(e) => setRow(i, { quantity: e.target.value })} />
            <Input aria-label={`Note ${i + 1}`} placeholder="Note (optional)" maxLength={200} value={r.notes} onChange={(e) => setRow(i, { notes: e.target.value })} />
            <Button type="button" variant="ghost" size="icon" aria-label={`Remove line ${i + 1}`} disabled={rows.length === 1} onClick={() => { setTouched(true); setRows((rs) => rs.filter((_, j) => j !== i)) }}><Trash2 className="size-4" aria-hidden /></Button>
          </div>
        ))}
        <p className="text-xs text-muted-foreground">Quantities are in the product's own unit. Prices are set when the order is made.</p>
      </section>

      {save.error && <p role="alert" className="text-sm text-destructive">{save.error.message}</p>}
      {optionsError && <p role="alert" className="text-sm text-destructive">Could not load warehouses or products. Reload the page to try again.</p>}
      <div className="sticky bottom-0 -mx-1 flex items-center justify-end gap-2 border-t bg-background/95 px-1 py-3 backdrop-blur">
        <Button type="button" variant="outline" render={<Link to={id ? `/requisitions/${id}` : '/requisitions'} />}>Cancel</Button>
        <Button type="submit" disabled={save.isPending || optionsLoading || !!optionsError}>{id ? 'Save draft' : 'Create draft'}</Button>
      </div>
    </form>
  )
}
