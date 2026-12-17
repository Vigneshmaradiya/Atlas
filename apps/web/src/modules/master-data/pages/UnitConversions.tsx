import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok, done } from '@/api/call'
import type { components } from '@/api/schema'
import { OptionSelect } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { EmptyState, PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { useMe } from '@/shell/me'

type Conversion = components['schemas']['UnitConversion']

export default function UnitConversions() {
  const qc = useQueryClient()
  const { can } = useMe()
  const canWrite = can('product.write')
  const [open, setOpen] = useState(false)
  const [form, setForm] = useState({ from: '', to: '', factor: '' })
  const units = useQuery({ queryKey: ['units'], queryFn: () => ok(api.GET('/units')) })
  const conversions = useQuery({ queryKey: ['unit-conversions'], queryFn: () => ok(api.GET('/unit-conversions')) })
  const options = (units.data ?? []).map((u) => ({ value: u.id, label: u.code }))
  const create = useMutation({
    mutationFn: () => done(api.POST('/unit-conversions', { body: { from_unit_id: form.from || options[0]?.value || '', to_unit_id: form.to || options[1]?.value || options[0]?.value || '', factor: form.factor } })),
    onSuccess: () => { toast.success('Conversion added'); setOpen(false); setForm({ from: '', to: '', factor: '' }); return qc.invalidateQueries({ queryKey: ['unit-conversions'] }) },
  })
  const columns: GridColumn<Conversion>[] = [
    { id: 'from', header: 'One of', sortable: true, value: (c) => c.from_code, render: (c) => <span className="font-medium">1 {c.from_code}</span> },
    { id: 'factor', header: 'Equals', kind: 'number', value: (c) => c.factor },
    { id: 'to', header: 'Of', sortable: true, value: (c) => c.to_code },
  ]
  return (
    <div className="space-y-6">
      <PageHeader title="Unit conversions" description="Lets an order line use a unit such as BOX for a product counted in PCS. Stock is always counted in the product's own unit. Each conversion goes one way; add the reverse if you need it."
        actions={canWrite && <Button onClick={() => { create.reset(); setOpen(true) }}>Add conversion</Button>} />
      <DataGrid cards caption="Unit conversions" columns={columns} rows={conversions.data} getRowId={(c) => c.id} loading={conversions.isFetching} error={conversions.error} onRetry={() => conversions.refetch()}
        columnPicker={false} empty={<EmptyState title="No conversions yet" hint="Add one, for example 1 BOX equals 12 PCS." />} />
      <FormDialog title="Add conversion" description="For example: 1 BOX equals 12 PCS." open={open} onOpenChange={setOpen} onSubmit={() => create.mutate()} pending={create.isPending} error={create.error} submitLabel="Add conversion" disabled={options.length < 2}>
        <div className="grid gap-4 sm:grid-cols-3">
          <Field label="One of"><OptionSelect label="From unit" className="w-full" value={form.from || options[0]?.value || ''} onChange={(v) => setForm({ ...form, from: v })} options={options} /></Field>
          <Field label="Equals" htmlFor="uc-factor"><Input id="uc-factor" inputMode="decimal" pattern="[0-9]+(\\.[0-9]{1,6})?" required value={form.factor} onChange={(e) => setForm({ ...form, factor: e.target.value })} /></Field>
          <Field label="Of"><OptionSelect label="To unit" className="w-full" value={form.to || options[1]?.value || options[0]?.value || ''} onChange={(v) => setForm({ ...form, to: v })} options={options} /></Field>
        </div>
      </FormDialog>
    </div>
  )
}
