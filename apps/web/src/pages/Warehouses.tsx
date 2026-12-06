import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { api } from '@/api/client'
import { ok, done } from '@/api/call'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'

export default function Warehouses() {
  const qc = useQueryClient()
  const [code, setCode] = useState('')
  const [name, setName] = useState('')
  const [companyId, setCompanyId] = useState('')

  const companies = useQuery({
    queryKey: ['companies'],
    queryFn: async () => {
      return ok(api.GET('/companies'))
    },
  })
  const warehouses = useQuery({
    queryKey: ['warehouses'],
    queryFn: async () => {
      return ok(api.GET('/warehouses'))
    },
  })
  const refresh = () => qc.invalidateQueries({ queryKey: ['warehouses'] })

  const create = useMutation({
    mutationFn: async () => {
      await done(api.POST('/warehouses', {
        body: { code, name, company_id: companyId || companies.data?.[0]?.id || '' },
      }))
    },
    onSuccess: () => {
      setCode('')
      setName('')
      return refresh()
    },
  })
  const toggle = useMutation({
    mutationFn: async (w: { id: string; active: boolean }) => {
      await done(api.PATCH('/warehouses/{id}', {
        params: { path: { id: w.id } },
        body: { active: !w.active },
      }))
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
      {problem && <p className="text-sm text-destructive">{problem.message}</p>}

      {warehouses.isPending && <p>Loading…</p>}
      {warehouses.error && <p className="text-destructive">{warehouses.error.message}</p>}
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
              <TableRow key={w.id} className={w.active ? '' : 'text-muted-foreground'}>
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
