import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { api } from '@/api/client'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { message } from '@/lib/errors'

export default function Warehouses() {
  const qc = useQueryClient()
  const [code, setCode] = useState('')
  const [name, setName] = useState('')
  const [companyId, setCompanyId] = useState('')

  const companies = useQuery({
    queryKey: ['companies'],
    queryFn: async () => {
      const { data, error, response } = await api.GET('/companies')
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
  const refresh = () => qc.invalidateQueries({ queryKey: ['warehouses'] })

  const create = useMutation({
    mutationFn: async () => {
      const { error, response } = await api.POST('/warehouses', {
        body: { code, name, company_id: companyId || companies.data?.[0]?.id || '' },
      })
      if (!response.ok) throw new Error(message(response.status, error?.error?.message))
    },
    onSuccess: () => {
      setCode('')
      setName('')
      return refresh()
    },
  })
  const toggle = useMutation({
    mutationFn: async (w: { id: string; active: boolean }) => {
      const { error, response } = await api.PATCH('/warehouses/{id}', {
        params: { path: { id: w.id } },
        body: { active: !w.active },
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
      <h1 className="text-xl font-semibold">Warehouses</h1>
      <form onSubmit={submit} className="flex flex-wrap items-end gap-3">
        <div className="space-y-1.5">
          <Label htmlFor="wcode">Code</Label>
          <Input id="wcode" value={code} onChange={(e) => setCode(e.target.value)} maxLength={20} required />
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="wname">Name</Label>
          <Input id="wname" value={name} onChange={(e) => setName(e.target.value)} maxLength={200} required />
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="wco">Company</Label>
          <select
            id="wco"
            className="h-8 rounded-lg border bg-transparent px-2.5 text-sm"
            value={companyId || companies.data?.[0]?.id || ''}
            onChange={(e) => setCompanyId(e.target.value)}
          >
            {companies.data?.map((c) => (
              <option key={c.id} value={c.id}>{c.name}</option>
            ))}
          </select>
        </div>
        <Button type="submit" disabled={create.isPending || !companies.data?.length}>Create</Button>
      </form>
      {problem && <p className="text-sm text-red-600">{problem.message}</p>}

      {warehouses.isPending && <p>Loading…</p>}
      {warehouses.error && <p className="text-red-600">{warehouses.error.message}</p>}
      {warehouses.data && (
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>Code</TableHead>
              <TableHead>Name</TableHead>
              <TableHead>Company</TableHead>
              <TableHead>Status</TableHead>
              <TableHead />
            </TableRow>
          </TableHeader>
          <TableBody>
            {warehouses.data.map((w) => (
              <TableRow key={w.id} className={w.active ? '' : 'text-neutral-400'}>
                <TableCell className="font-mono">{w.code}</TableCell>
                <TableCell>{w.name}</TableCell>
                <TableCell>{w.company_name}</TableCell>
                <TableCell>{w.active ? 'Active' : 'Inactive'}</TableCell>
                <TableCell>
                  <Button variant="outline" size="sm" onClick={() => toggle.mutate(w)}>
                    {w.active ? 'Deactivate' : 'Activate'}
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
