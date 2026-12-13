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
import { ConnectionBadge, InviteButton } from '@/components/partner'
import { linkOf, usePartnerLinks } from '@/lib/partner'
import { useMe } from '@/shell/me'
import { CodeChip } from '@/components/cells'

export default function SupplierDetail() {
  const { id } = useParams()
  const qc = useQueryClient()
  const { can } = useMe()
  const canWrite = can('supplier.write')
  const suppliers = useQuery({ queryKey: ['supplier', id], queryFn: () => ok(api.GET('/suppliers/{id}', { params: { path: { id: id! } } })) })
  const defs = useCustomFields('supplier')
  const partners = usePartnerLinks()
  const link = linkOf(partners.data, 'supplier', id!)
  const s = suppliers.data
  const [editing, setEditing] = useState(false)
  const [form, setForm] = useState({ name: '', email: '', phone: '' })
  const [ext, setExt] = useState<CustomValues>({})

  const save = useMutation({
    mutationFn: () => done(api.PATCH('/suppliers/{id}', { params: { path: { id: id! } }, body: { name: form.name, email: form.email, phone: form.phone, extensions: extensionsBody(defs.data, ext, s?.extensions) } })),
    onSuccess: () => { toast.success(`${form.name} saved`); setEditing(false); return Promise.all([qc.invalidateQueries({ queryKey: ['suppliers'] }), qc.invalidateQueries({ queryKey: ['supplier', id] })]) },
  })
  const open = () => {
    if (!s) return
    save.reset(); setForm({ name: s.name, email: s.email ?? '', phone: s.phone ?? '' }); setExt(valuesFrom(defs.data, s.extensions)); setEditing(true)
  }

  if (!s) return suppliers.isPending ? <Skeleton className="h-40 w-full" /> : <EmptyState title="Supplier not found" hint="It may belong to another organisation or no longer exist." />
  return (
    <div className="space-y-6">
      <RecordHeader title={s.name} meta={<><CodeChip>{s.code}</CodeChip><ActiveBadge active={s.active} /></>}
        actions={<>{canWrite && <Button onClick={open}>Edit supplier</Button>}{s.active && <InviteButton kind="supplier" party={s} link={link} />}</>} />
      <RecordSection title="Details"><Details items={[{ label: 'Code', value: s.code }, { label: 'Name', value: s.name }, { label: 'Email', value: s.email }, { label: 'Phone', value: s.phone }, ...(partners.data ? [{ label: 'Atlas connection', value: <ConnectionBadge link={link} /> }] : [])]} /></RecordSection>
      <RecordSection title="Custom fields"><CustomFieldDetails defs={defs.data} extensions={s.extensions} /></RecordSection>
      <FormDialog title="Edit supplier" open={editing} onOpenChange={setEditing} onSubmit={() => save.mutate()} pending={save.isPending} error={save.error} submitLabel="Save supplier">
        <div className="grid gap-4 sm:grid-cols-2">
          <Field label="Name" htmlFor="sd-name"><Input id="sd-name" value={form.name} onChange={(e) => setForm({ ...form, name: e.target.value })} maxLength={200} required /></Field>
          <Field label="Email" htmlFor="sd-email"><Input id="sd-email" type="email" value={form.email} onChange={(e) => setForm({ ...form, email: e.target.value })} /></Field>
          <Field label="Phone" htmlFor="sd-phone"><Input id="sd-phone" value={form.phone} onChange={(e) => setForm({ ...form, phone: e.target.value })} maxLength={30} /></Field>
          <CustomFieldInputs defs={defs.data} values={ext} onChange={setExt} />
        </div>
      </FormDialog>
    </div>
  )
}
