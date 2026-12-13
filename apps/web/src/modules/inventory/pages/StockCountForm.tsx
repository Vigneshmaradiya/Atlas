import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { Link, useNavigate } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { OptionSelect } from '@/components/controls'
import { PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { message } from '@/lib/errors'

/** Opens a count of every product that has stock in the chosen warehouse. */
export default function StockCountForm() {
  const navigate = useNavigate()
  const qc = useQueryClient()
  const warehouses = useQuery({ queryKey: ['warehouses'], queryFn: () => ok(api.GET('/warehouses')) })
  const active = (warehouses.data ?? []).filter((w) => w.active)
  const [warehouseId, setWarehouseId] = useState('')
  const [reason, setReason] = useState('')
  const open = useMutation({
    mutationFn: async () => {
      const res = await api.POST('/stock-counts', { body: { warehouse_id: warehouseId || active[0]?.id || '', reason: reason || null } })
      if (!res.response.ok || !res.data) throw new Error(message(res.response.status, res.error?.error?.message))
      return res.data
    },
    onSuccess: async (c) => {
      await qc.invalidateQueries({ queryKey: ['stock-counts'] })
      navigate(`/stock-counts/${c.id}`)
    },
  })
  const submit = (e: FormEvent) => { e.preventDefault(); open.mutate() }
  return (
    <form onSubmit={submit} className="space-y-6 pb-24">
      <PageHeader title="New stock count" description="Lists every product with stock in the warehouse and notes what the books say now. You then enter what you find." />
      <section aria-labelledby="sc-details" className="space-y-4 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
        <h2 id="sc-details" className="text-base font-semibold">Count details</h2>
        <div className="grid gap-4 sm:grid-cols-2">
          <div className="space-y-1.5">
            <Label>Warehouse</Label>
            <OptionSelect label="Warehouse" className="w-full" value={warehouseId || active[0]?.id || ''} onChange={setWarehouseId}
              options={active.map((w) => ({ value: w.id, label: `${w.name} (${w.code})` }))} />
          </div>
          <div className="space-y-1.5">
            <Label htmlFor="sc-reason">Reason</Label>
            <Input id="sc-reason" value={reason} maxLength={500} placeholder="Cycle count, damage, found stock" onChange={(e) => setReason(e.target.value)} />
          </div>
        </div>
      </section>
      {open.error && <p role="alert" className="text-sm text-destructive">{open.error.message}</p>}
      {warehouses.error && <p role="alert" className="text-sm text-destructive">Could not load warehouses. Reload the page to try again.</p>}
      <div className="sticky bottom-0 -mx-1 flex items-center justify-end gap-2 border-t bg-background/95 px-1 py-3 backdrop-blur">
        <Button type="button" variant="outline" render={<Link to="/stock-counts" />}>Cancel</Button>
        <Button type="submit" disabled={open.isPending || warehouses.isPending || !!warehouses.error || active.length === 0}>Open count</Button>
      </div>
    </form>
  )
}
