import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { api } from '@/api/client'
import { message } from '@/lib/errors'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'

export default function Companies() {
  const qc = useQueryClient()
  const [name, setName] = useState('')

  const list = useQuery({
    queryKey: ['companies'],
    queryFn: async () => {
      const { data, error, response } = await api.GET('/companies')
      if (!response.ok || !data) throw new Error(message(response.status, error?.error?.message))
      return data
    },
  })

  const create = useMutation({
    mutationFn: async (name: string) => {
      const { error, response } = await api.POST('/companies', { body: { name } })
      if (!response.ok) throw new Error(message(response.status, error?.error?.message))
    },
    onSuccess: () => {
      setName('')
      return qc.invalidateQueries({ queryKey: ['companies'] })
    },
  })

  const submit = (e: FormEvent) => {
    e.preventDefault()
    create.mutate(name)
  }

  return (
    <div className="space-y-6">
      <h1 className="text-xl font-semibold">Companies</h1>

      <form onSubmit={submit} className="flex items-end gap-3">
        <div className="space-y-1.5">
          <Label htmlFor="name">New company</Label>
          <Input id="name" value={name} onChange={(e) => setName(e.target.value)} maxLength={200} required />
        </div>
        <Button type="submit" disabled={create.isPending}>Create</Button>
      </form>
      {create.error && <p className="text-sm text-red-600">{create.error.message}</p>}

      {list.isPending && <p>Loading…</p>}
      {list.error && <p className="text-red-600">{list.error.message}</p>}
      {list.data && (
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>Name</TableHead>
              <TableHead>Id</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {list.data.map((c) => (
              <TableRow key={c.id}>
                <TableCell>{c.name}</TableCell>
                <TableCell className="font-mono text-xs text-neutral-500">{c.id}</TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      )}
    </div>
  )
}
