import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { api } from '@/api/client'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { message } from '@/lib/errors'

const select = 'h-8 rounded-lg border bg-transparent px-2.5 text-sm'

/** Items at or below their reorder level, and a form to set a level. The list is computed live by the API. */
export default function ReorderLevels() {
  const qc = useQueryClient()
  const [product, setProduct] = useState('')
  const [warehouse, setWarehouse] = useState('')
  const [level, setLevel] = useState('')

  const low = useQuery({
    queryKey: ['stock', 'low'],
    queryFn: async () => {
      const { data, error, response } = await api.GET('/stock/low')
      if (!response.ok || !data) throw new Error(message(response.status, error?.error?.message))
      return data
    },
  })
  const products = useQuery({
    queryKey: ['products'],
    queryFn: async () => {
      const { data, error, response } = await api.GET('/products')
      if (!response.ok || !data) throw new Error(message(response.status, error?.error?.message))
      return data
    },
  })
  const warehouses = useQuery({
    queryKey: ['warehouses'],
    queryFn: async () => {
      const { data, error, response } = await api.GET('/warehouses')
      if (!response.ok || !data) throw new Error(message(response.status, error?.error?.message))
      return data
    },
  })
  const save = useMutation({
    mutationFn: async () => {
      const { error, response } = await api.PUT('/reorder-levels', {
        body: {
          product_id: product || products.data?.[0]?.id || '',
          warehouse_id: warehouse || warehouses.data?.[0]?.id || '',
          level,
        },
      })
      if (!response.ok) throw new Error(message(response.status, error?.error?.message))
    },
    onSuccess: () => {
      setLevel('')
      return qc.invalidateQueries({ queryKey: ['stock', 'low'] })
    },
  })
  const submit = (e: FormEvent) => {
    e.preventDefault()
    save.mutate()
  }

  return (
    <section className="space-y-3">
      <h2 className="font-semibold">Needs reordering</h2>
      {low.error && <p className="text-red-600">{low.error.message}</p>}
      <Table>
        <TableHeader>
          <TableRow><TableHead>Company</TableHead><TableHead>Product</TableHead><TableHead>Warehouse</TableHead><TableHead className="text-right">On hand</TableHead><TableHead className="text-right">Reorder level</TableHead></TableRow>
        </TableHeader>
        <TableBody>
          {low.data?.map((l) => (
            <TableRow key={`${l.product_id}-${l.warehouse_id}`}>
              <TableCell>{l.company_name}</TableCell>
              <TableCell>{l.sku} — {l.product_name}</TableCell>
              <TableCell>{l.warehouse_code}</TableCell>
              <TableCell className="text-right">{l.quantity} {l.unit_code}</TableCell>
              <TableCell className="text-right">{l.level} {l.unit_code}</TableCell>
            </TableRow>
          ))}
          {low.data?.length === 0 && <TableRow><TableCell colSpan={5} className="text-center text-neutral-500">Nothing is at or below its reorder level.</TableCell></TableRow>}
        </TableBody>
      </Table>
      <form onSubmit={submit} className="flex flex-wrap items-end gap-3">
        <div className="space-y-1.5">
          <Label htmlFor="rl-product">Product</Label>
          <select id="rl-product" className={select} value={product || products.data?.[0]?.id || ''} onChange={(e) => setProduct(e.target.value)}>
            {products.data?.map((p) => <option key={p.id} value={p.id}>{p.sku}</option>)}
          </select>
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="rl-warehouse">Warehouse</Label>
          <select id="rl-warehouse" className={select} value={warehouse || warehouses.data?.[0]?.id || ''} onChange={(e) => setWarehouse(e.target.value)}>
            {warehouses.data?.map((w) => <option key={w.id} value={w.id}>{w.code}</option>)}
          </select>
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="rl-level">Reorder level</Label>
          <Input id="rl-level" className="w-28" inputMode="decimal" pattern="[0-9]+(\.[0-9]{1,4})?" required value={level} onChange={(e) => setLevel(e.target.value)} />
        </div>
        <Button type="submit" disabled={save.isPending}>Set level</Button>
      </form>
      {save.error && <p className="text-sm text-red-600">{save.error.message}</p>}
    </section>
  )
}
