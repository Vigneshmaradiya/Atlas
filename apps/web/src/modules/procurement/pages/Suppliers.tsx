import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { api } from '@/api/client'
import { ok, done } from '@/api/call'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'

export default function Suppliers() {
  const qc = useQueryClient()
  const [code, setCode] = useState('')
  const [name, setName] = useState('')
  const [email, setEmail] = useState('')
  const [phone, setPhone] = useState('')

  const suppliers = useQuery({
    queryKey: ['suppliers'],
    queryFn: async () => {
      return ok(api.GET('/suppliers'))
    },
  })
  const refresh = () => qc.invalidateQueries({ queryKey: ['suppliers'] })

  const create = useMutation({
    mutationFn: async () => {
      await done(api.POST('/suppliers', {
        body: { code, name, email: email || null, phone: phone || null },
      }))
    },
    onSuccess: () => {
      setCode('')
      setName('')
      setEmail('')
      setPhone('')
      return refresh()
    },
  })
  const toggle = useMutation({
    mutationFn: async (s: { id: string; active: boolean }) => {
      await done(api.PATCH('/suppliers/{id}', {
        params: { path: { id: s.id } },
        body: { active: !s.active },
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
      <h1 className="text-xl font-semibold">Suppliers</h1>
      <form onSubmit={submit} className="flex flex-wrap items-end gap-3">
        <div className="space-y-1.5">
          <Label htmlFor="scode">Code</Label>
          <Input id="scode" value={code} onChange={(e) => setCode(e.target.value)} maxLength={20} required />
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="sname">Name</Label>
          <Input id="sname" value={name} onChange={(e) => setName(e.target.value)} maxLength={200} required />
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="semail">Email</Label>
          <Input id="semail" type="email" value={email} onChange={(e) => setEmail(e.target.value)} />
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="sphone">Phone</Label>
          <Input id="sphone" value={phone} onChange={(e) => setPhone(e.target.value)} maxLength={30} />
        </div>
        <Button type="submit" disabled={create.isPending}>Create</Button>
      </form>
      {problem && <p className="text-sm text-destructive">{problem.message}</p>}

      {suppliers.isPending && <p>Loading…</p>}
      {suppliers.error && <p className="text-destructive">{suppliers.error.message}</p>}
      {suppliers.data && (
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>Code</TableHead>
              <TableHead>Name</TableHead>
              <TableHead>Email</TableHead>
              <TableHead>Phone</TableHead>
              <TableHead>Status</TableHead>
              <TableHead />
            </TableRow>
          </TableHeader>
          <TableBody>
            {suppliers.data.map((s) => (
              <TableRow key={s.id} className={s.active ? '' : 'text-muted-foreground'}>
                <TableCell className="font-mono">{s.code}</TableCell>
                <TableCell>{s.name}</TableCell>
                <TableCell>{s.email}</TableCell>
                <TableCell>{s.phone}</TableCell>
                <TableCell>{s.active ? 'Active' : 'Inactive'}</TableCell>
                <TableCell>
                  <Button variant="outline" size="sm" onClick={() => toggle.mutate(s)}>
                    {s.active ? 'Deactivate' : 'Activate'}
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
