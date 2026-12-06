import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { api } from '@/api/client'
import { message } from '@/lib/errors'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'

export default function Products() {
  const qc = useQueryClient()
  const [sku, setSku] = useState('')
  const [name, setName] = useState('')
  const [unitId, setUnitId] = useState('')

  const units = useQuery({
    queryKey: ['units'],
    queryFn: async () => {
      const { data, error, response } = await api.GET('/units')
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

  const refresh = () => qc.invalidateQueries({ queryKey: ['products'] })

  const create = useMutation({
    mutationFn: async () => {
      const { error, response } = await api.POST('/products', {
        body: { sku, name, unit_id: unitId || units.data?.[0]?.id || '' },
      })
      if (!response.ok) throw new Error(message(response.status, error?.error?.message))
    },
    onSuccess: () => {
      setSku('')
      setName('')
      return refresh()
    },
  })

  const toggle = useMutation({
    mutationFn: async (p: { id: string; active: boolean }) => {
      const { error, response } = await api.PATCH('/products/{id}', {
        params: { path: { id: p.id } },
        body: { active: !p.active },
      })
      if (!response.ok) throw new Error(message(response.status, error?.error?.message))
    },
    onSuccess: refresh,
  })

  const submit = (e: FormEvent) => {
    e.preventDefault()
    create.mutate()
  }
  const problem = create.error ?? toggle.error

  return (
    <div className="space-y-6">
      <h1 className="text-xl font-semibold">Products</h1>

      <form onSubmit={submit} className="flex flex-wrap items-end gap-3">
        <div className="space-y-1.5">
          <Label htmlFor="sku">SKU</Label>
          <Input id="sku" value={sku} onChange={(e) => setSku(e.target.value)} maxLength={40} required />
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="pname">Name</Label>
          <Input id="pname" value={name} onChange={(e) => setName(e.target.value)} maxLength={200} required />
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="unit">Unit</Label>
          <select
            id="unit"
            className="h-8 rounded-lg border bg-transparent px-2.5 text-sm"
            value={unitId || units.data?.[0]?.id || ''}
            onChange={(e) => setUnitId(e.target.value)}
          >
            {units.data?.map((u) => (
              <option key={u.id} value={u.id}>{u.code}</option>
            ))}
          </select>
        </div>
        <Button type="submit" disabled={create.isPending || !units.data?.length}>Create</Button>
      </form>
      {problem && <p className="text-sm text-red-600">{problem.message}</p>}

      {products.isPending && <p>Loading…</p>}
      {products.error && <p className="text-red-600">{products.error.message}</p>}
      {products.data && (
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>SKU</TableHead>
              <TableHead>Name</TableHead>
              <TableHead>Unit</TableHead>
              <TableHead>Status</TableHead>
              <TableHead />
            </TableRow>
          </TableHeader>
          <TableBody>
            {products.data.map((p) => (
              <TableRow key={p.id} className={p.active ? '' : 'text-neutral-400'}>
                <TableCell className="font-mono">{p.sku}</TableCell>
                <TableCell>{p.name}</TableCell>
                <TableCell>{p.unit_code}</TableCell>
                <TableCell>{p.active ? 'Active' : 'Inactive'}</TableCell>
                <TableCell>
                  <Button variant="outline" size="sm" onClick={() => toggle.mutate(p)}>
                    {p.active ? 'Deactivate' : 'Activate'}
                  </Button>
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      )}
    </div>
  )
}
