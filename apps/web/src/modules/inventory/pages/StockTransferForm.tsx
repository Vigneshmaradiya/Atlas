import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useState, type FormEvent } from 'react'
import { Plus, Trash2 } from 'lucide-react'
import { Link, useNavigate } from 'react-router'
import { api } from '@/api/client'
import { allPages } from '@/api/all-pages'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { OptionSelect } from '@/components/controls'
import { PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { message } from '@/lib/errors'

type Body = components['schemas']['TransferInput']
type Row = { product_id: string; quantity: string }
const blankRow: Row = { product_id: '', quantity: '' }

/** Posts a transfer between two warehouses of one company. Stock moves the moment it is saved. */
export default function StockTransferForm() {
  const navigate = useNavigate()
  const qc = useQueryClient()
  const warehouses = useQuery({ queryKey: ['warehouses'], queryFn: () => ok(api.GET('/warehouses')) })
  const products = useQuery({
    queryKey: ['products', 'options'],
    queryFn: () => allPages((offset) => ok(api.GET('/products', { params: { query: { limit: 200, offset, sort: 'name' } } }))),
  })
  const active = (warehouses.data ?? []).filter((w) => w.active)
  const [fromId, setFromId] = useState('')
  const [toId, setToId] = useState('')
  const [notes, setNotes] = useState('')
  const [rows, setRows] = useState<Row[]>([blankRow])
  const [touched, setTouched] = useState(false)
  useEffect(() => {
    if (!touched) return
    const warn = (e: BeforeUnloadEvent) => e.preventDefault()
    window.addEventListener('beforeunload', warn)
    return () => window.removeEventListener('beforeunload', warn)
  }, [touched])

  const from = fromId || active[0]?.id || ''
  const fromCompany = active.find((w) => w.id === from)?.company_id
  // Only the same company's other warehouses can receive: the server refuses anything else.
  const toChoices = active.filter((w) => w.company_id === fromCompany && w.id !== from)
  const to = toChoices.some((w) => w.id === toId) ? toId : toChoices[0]?.id || ''
  const activeProducts = products.data?.filter((p) => p.active) ?? []
  const label = (w: { name: string; code: string }) => `${w.name} (${w.code})`

  const save = useMutation({
    mutationFn: async () => {
      const body: Body = {
        from_warehouse_id: from,
        to_warehouse_id: to,
        notes: notes || null,
        lines: rows.map((r) => ({ product_id: r.product_id || activeProducts[0]?.id || '', quantity: r.quantity })),
      }
      const res = await api.POST('/stock-transfers', { body })
      if (!res.response.ok || !res.data) throw new Error(message(res.response.status, res.error?.error?.message))
      return res.data
    },
    onSuccess: async (t) => {
      setTouched(false)
      await qc.invalidateQueries({ queryKey: ['stock-transfers'] })
      await qc.invalidateQueries({ queryKey: ['stock'] })
      navigate(`/stock-transfers/${t.id}`)
    },
  })
  const setRow = (i: number, patch: Partial<Row>) => { setTouched(true); setRows((rs) => rs.map((r, j) => (j === i ? { ...r, ...patch } : r))) }
  const submit = (e: FormEvent) => { e.preventDefault(); save.mutate() }
  const productOptions = activeProducts.map((p) => ({ value: p.id, label: `${p.name} (${p.sku}, ${p.unit_code})` }))
  const loading = warehouses.isPending || products.isPending
  const failed = warehouses.error ?? products.error

  return (
    <form onSubmit={submit} onInput={() => setTouched(true)} className="space-y-6 pb-24">
      <PageHeader title="New stock transfer" description="Moves stock between two warehouses of one company, right away. It cannot be edited afterwards; transfer back to correct it." />
      <section aria-labelledby="st-details" className="space-y-4 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
        <h2 id="st-details" className="text-base font-semibold">Transfer details</h2>
        <div className="grid gap-4 sm:grid-cols-2">
          <div className="space-y-1.5">
            <Label>From warehouse</Label>
            <OptionSelect label="From warehouse" className="w-full" value={from} onChange={(v) => { setFromId(v); setTouched(true) }} options={active.map((w) => ({ value: w.id, label: label(w) }))} />
          </div>
          <div className="space-y-1.5">
            <Label>To warehouse</Label>
            <OptionSelect label="To warehouse" className="w-full" value={to} onChange={setToId} options={toChoices.map((w) => ({ value: w.id, label: label(w) }))} />
            {toChoices.length === 0 && !loading && <p className="text-xs text-muted-foreground">This company has no other active warehouse to move stock to.</p>}
          </div>
          <div className="space-y-1.5 sm:col-span-2">
            <Label htmlFor="st-notes">Notes</Label>
            <Input id="st-notes" value={notes} maxLength={1000} placeholder="Why it is moving" onChange={(e) => setNotes(e.target.value)} />
          </div>
        </div>
      </section>
      <section aria-labelledby="st-items" className="space-y-3 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
        <div className="flex items-center justify-between gap-3">
          <h2 id="st-items" className="text-base font-semibold">Items</h2>
          <Button type="button" variant="outline" size="sm" onClick={() => { setTouched(true); setRows((rs) => [...rs, blankRow]) }}><Plus className="size-4" aria-hidden />Add line</Button>
        </div>
        {rows.map((r, i) => (
          <div key={i} className="grid grid-cols-2 items-center gap-3 rounded-dense border bg-background p-3 lg:grid-cols-[2rem_minmax(0,1fr)_8rem_2.25rem] lg:border-0 lg:bg-transparent lg:p-0">
            <span className="hidden text-sm tabular-nums text-muted-foreground lg:block">{i + 1}</span>
            <div className="col-span-2 lg:col-span-1">
              <OptionSelect label={`Product ${i + 1}`} className="w-full" value={r.product_id || productOptions[0]?.value || ''} onChange={(v) => setRow(i, { product_id: v })} options={productOptions} />
            </div>
            <Input aria-label={`Quantity ${i + 1}`} placeholder="Quantity" inputMode="decimal" pattern="[0-9]+(\.[0-9]{1,4})?" required value={r.quantity} onChange={(e) => setRow(i, { quantity: e.target.value })} />
            <Button type="button" variant="ghost" size="icon" aria-label={`Remove line ${i + 1}`} disabled={rows.length === 1} onClick={() => { setTouched(true); setRows((rs) => rs.filter((_, j) => j !== i)) }}><Trash2 className="size-4" aria-hidden /></Button>
          </div>
        ))}
        <p className="text-xs text-muted-foreground">Quantities are in the product's own unit. A transfer that the source warehouse cannot cover is refused whole.</p>
      </section>
      {save.error && <p role="alert" className="text-sm text-destructive">{save.error.message}</p>}
      {failed && <p role="alert" className="text-sm text-destructive">Could not load warehouses or products. Reload the page to try again.</p>}
      <div className="sticky bottom-0 -mx-1 flex items-center justify-end gap-2 border-t bg-background/95 px-1 py-3 backdrop-blur">
        <Button type="button" variant="outline" render={<Link to="/stock-transfers" />}>Cancel</Button>
        <Button type="submit" disabled={save.isPending || loading || !!failed || !to}>Post transfer</Button>
      </div>
    </form>
  )
}
