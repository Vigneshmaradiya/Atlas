import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { useParams } from 'react-router'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok, done } from '@/api/call'
import { CustomFieldInputs } from '@/components/custom-fields'
import { extensionsBody, useCustomFields, valuesFrom, type CustomValues } from '@/components/custom-fields-lib'
import { Field, FormDialog } from '@/components/form'
import { ActiveBadge, EmptyState } from '@/components/page'
import { CustomFieldDetails, Details, RecordHeader, RecordSection } from '@/components/record'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { useMe } from '@/shell/me'
import { CodeChip } from '@/components/cells'

export default function ProductDetail() {
  const { id } = useParams()
  const qc = useQueryClient()
  const { can } = useMe()
  const canWrite = can('product.write')
  const products = useQuery({ queryKey: ['product', id], queryFn: () => ok(api.GET('/products/{id}', { params: { path: { id: id! } } })) })
  const defs = useCustomFields('product')
  const p = products.data
  const [editing, setEditing] = useState(false)
  const [name, setName] = useState('')
  const [ext, setExt] = useState<CustomValues>({})

  const save = useMutation({
    mutationFn: () => done(api.PATCH('/products/{id}', { params: { path: { id: id! } }, body: { name, extensions: extensionsBody(defs.data, ext, p?.extensions) } })),
    onSuccess: () => { toast.success(`${name} saved`); setEditing(false); return Promise.all([qc.invalidateQueries({ queryKey: ['products'] }), qc.invalidateQueries({ queryKey: ['product', id] })]) },
  })
  const open = () => { if (!p) return; save.reset(); setName(p.name); setExt(valuesFrom(defs.data, p.extensions)); setEditing(true) }

  if (!p) return products.isPending ? <Skeleton className="h-40 w-full" /> : <EmptyState title="Product not found" hint="It may belong to another organisation or no longer exist." />
  return (
    <div className="space-y-6">
      <RecordHeader title={p.name} meta={<><CodeChip>{p.sku}</CodeChip><ActiveBadge active={p.active} /></>}
        actions={canWrite && <Button onClick={open}>Edit product</Button>} />
      <RecordSection title="Details"><Details items={[{ label: 'SKU', value: p.sku }, { label: 'Name', value: p.name }, { label: 'Counted in', value: p.unit_code }]} /></RecordSection>
      <RecordSection title="Custom fields"><CustomFieldDetails defs={defs.data} extensions={p.extensions} /></RecordSection>
      <FormDialog title="Edit product" description="The SKU and unit cannot be changed once stock exists." open={editing} onOpenChange={setEditing} onSubmit={() => save.mutate()} pending={save.isPending} error={save.error} submitLabel="Save product">
        <div className="grid gap-4 sm:grid-cols-2">
          <div className="sm:col-span-2"><Field label="Name" htmlFor="pd-name"><Input id="pd-name" value={name} onChange={(e) => setName(e.target.value)} maxLength={200} required /></Field></div>
          <CustomFieldInputs defs={defs.data} values={ext} onChange={setExt} />
        </div>
      </FormDialog>
    </div>
  )
}
