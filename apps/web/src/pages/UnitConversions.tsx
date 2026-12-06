import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { api } from '@/api/client'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { message } from '@/lib/errors'

const select = 'h-8 rounded-lg border bg-transparent px-2.5 text-sm'

export default function UnitConversions() {
  const qc = useQueryClient()
  const [from, setFrom] = useState('')
  const [to, setTo] = useState('')
  const [factor, setFactor] = useState('')

  const units = useQuery({
    queryKey: ['units'],
    queryFn: async () => {
      const { data, error, response } = await api.GET('/units')
      if (!response.ok || !data) throw new Error(message(response.status, error?.error?.message))
      return data
    },
  })
  const conversions = useQuery({
    queryKey: ['unit-conversions'],
    queryFn: async () => {
      const { data, error, response } = await api.GET('/unit-conversions')
      if (!response.ok || !data) throw new Error(message(response.status, error?.error?.message))
      return data
    },
  })
  const create = useMutation({
    mutationFn: async () => {
      const first = units.data?.[0]?.id ?? ''
      const { error, response } = await api.POST('/unit-conversions', {
        body: { from_unit_id: from || first, to_unit_id: to || units.data?.[1]?.id || first, factor },
      })
      if (!response.ok) throw new Error(message(response.status, error?.error?.message))
    },
    onSuccess: () => {
      setFactor('')
      return qc.invalidateQueries({ queryKey: ['unit-conversions'] })
    },
  })
  const submit = (e: FormEvent) => {
    e.preventDefault()
    create.mutate()
  }
  const options = units.data?.map((u) => <option key={u.id} value={u.id}>{u.code}</option>)

  return (
    <div className="space-y-6">
      <h1 className="text-xl font-semibold">Unit conversions</h1>
      <p className="text-sm text-neutral-500">
        “1 BOX = 12 PCS” lets a purchase order line be ordered in BOX for a product counted in PCS. Stock is always
        counted in the product’s own unit. Each conversion goes one way; add the reverse if you need it.
      </p>
      <form onSubmit={submit} className="flex flex-wrap items-end gap-3">
        <div className="space-y-1.5">
          <Label htmlFor="uc-from">1 of</Label>
          <select id="uc-from" className={select} value={from || units.data?.[0]?.id || ''} onChange={(e) => setFrom(e.target.value)}>{options}</select>
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="uc-factor">equals</Label>
          <Input id="uc-factor" className="w-28" inputMode="decimal" pattern="[0-9]+(\.[0-9]{1,6})?" required value={factor} onChange={(e) => setFactor(e.target.value)} />
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="uc-to">of</Label>
          <select id="uc-to" className={select} value={to || units.data?.[1]?.id || units.data?.[0]?.id || ''} onChange={(e) => setTo(e.target.value)}>{options}</select>
        </div>
        <Button type="submit" disabled={create.isPending}>Add</Button>
      </form>
      {create.error && <p className="text-sm text-red-600">{create.error.message}</p>}
      {conversions.error && <p className="text-red-600">{conversions.error.message}</p>}
      <Table>
        <TableHeader>
          <TableRow><TableHead>From</TableHead><TableHead className="text-right">Factor</TableHead><TableHead>To</TableHead></TableRow>
        </TableHeader>
        <TableBody>
          {conversions.data?.map((c) => (
            <TableRow key={c.id}>
              <TableCell>1 {c.from_code}</TableCell>
              <TableCell className="text-right">= {c.factor}</TableCell>
              <TableCell>{c.to_code}</TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}
