import { useMutation, useQueryClient } from '@tanstack/react-query'
import { useCallback, useMemo, useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { done } from '@/api/call'
import { OptionSelect } from '@/components/controls'
import { type CustomEntity, type FieldDef, useCustomFields } from '@/components/custom-fields-lib'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { ActiveBadge, EmptyState, PageHeader } from '@/components/page'
import { RowActions } from '@/components/row-actions'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { Textarea } from '@/components/ui/textarea'
import { GuidePanel } from '@/components/guide'
import { customFields as guide } from '@/help/integrations'

const KINDS = [
  { value: 'text', label: 'Text' }, { value: 'decimal', label: 'Number' }, { value: 'date', label: 'Date' },
  { value: 'boolean', label: 'Yes or no' }, { value: 'select', label: 'Pick list' },
]
const kindLabel = (k: string) => KINDS.find((x) => x.value === k)?.label ?? k

type Draft = { id?: string; label: string; key: string; kind: string; required: boolean; options: string; maxLength: string; scale: string; position: string }
const blank: Draft = { label: '', key: '', kind: 'text', required: false, options: '', maxLength: '', scale: '', position: '0' }

/** `Preferred since` becomes `preferred_since`: lower-case letters, digits and underscores, starting with a letter. */
const keyFrom = (label: string) => {
  const k = label.toLowerCase().replace(/[^a-z0-9]+/g, '_').replace(/^_+|_+$/g, '').slice(0, 40)
  return /^[a-z]/.test(k) ? k : k ? `f_${k}`.slice(0, 40) : ''
}
const num = (s: string) => (s.trim() === '' ? undefined : Number(s))

export default function CustomFields() {
  const qc = useQueryClient()
  const [entity, setEntity] = useState<CustomEntity>('supplier')
  const [draft, setDraft] = useState<Draft>()
  const [keyTouched, setKeyTouched] = useState(false)
  const defs = useCustomFields(entity)
  const refresh = () => qc.invalidateQueries({ queryKey: ['custom-fields'] })
  const lines = (d: Draft) => d.options.split('\n').map((o) => o.trim()).filter(Boolean)

  const save = useMutation({
    mutationFn: (d: Draft) => {
      const limits = { max_length: d.kind === 'text' ? num(d.maxLength) : undefined, scale: d.kind === 'decimal' ? num(d.scale) : undefined }
      return d.id
        ? done(api.PATCH('/custom-fields/{id}', { params: { path: { id: d.id } }, body: { label: d.label, required: d.required, position: num(d.position), options: d.kind === 'select' ? lines(d) : undefined, ...limits } }))
        : done(api.POST('/custom-fields', { body: { entity, key: d.key, label: d.label, kind: d.kind, required: d.required, position: num(d.position), options: d.kind === 'select' ? lines(d) : [], ...limits } }))
    },
    onSuccess: (_, d) => { toast.success(`${d.label} saved`); setDraft(undefined); return refresh() },
  })
  const toggle = useMutation({
    mutationFn: (f: FieldDef) => done(api.PATCH('/custom-fields/{id}', { params: { path: { id: f.id } }, body: { active: !f.active } })),
    onSuccess: (_, f) => { toast.success(`${f.label} ${f.active ? 'switched off' : 'switched on'}`); return refresh() },
    onError: (e) => toast.error(e.message),
  })
  const open = useCallback((d: Draft) => { save.reset(); setKeyTouched(!!d.id); setDraft(d) }, [save])

  const columns = useMemo<GridColumn<FieldDef>[]>(() => [
    { id: 'label', header: 'Field', sortable: true, value: (f) => f.label, render: (f) => <span className="font-medium">{f.label}</span> },
    { id: 'key', header: 'Key', kind: 'mono', value: (f) => f.key },
    { id: 'kind', header: 'Type', value: (f) => kindLabel(f.kind) },
    { id: 'required', header: 'Required', value: (f) => (f.required ? 'Required' : ''), render: (f) => (f.required ? <Badge variant="neutral">Required</Badge> : null) },
    { id: 'status', header: 'Status', value: (f) => (f.active ? 'Active' : 'Off'), render: (f) => <ActiveBadge active={f.active} /> },
    { id: 'actions', header: 'Actions', value: () => '', render: (f) => (
      <RowActions label={`Actions for ${f.label}`} actions={[
        { label: 'Edit', onSelect: () => open({ id: f.id, label: f.label, key: f.key, kind: f.kind, required: f.required, options: f.options.join('\n'), maxLength: f.max_length?.toString() ?? '', scale: f.scale?.toString() ?? '', position: String(f.position) }) },
        { label: f.active ? 'Switch off' : 'Switch on', onSelect: () => toggle.mutate(f), disabled: toggle.isPending },
      ]} />) },
  ], [toggle, open])

  const editing = !!draft?.id
  return (
    <div className="space-y-6">
      <PageHeader title="Custom fields" description="Extra information your organisation keeps on suppliers, products and purchase orders. New fields appear in the forms and, once turned on in Columns, in the lists."
        actions={<Button onClick={() => open(blank)}>New field</Button>} />
      <GuidePanel topic={guide} onUseExample={() => { setEntity('supplier'); open({ ...blank, label: 'Preferred since', key: 'preferred_since', kind: 'date' }) }} />
      <Tabs value={entity} onValueChange={(v) => setEntity(v as CustomEntity)}>
        <TabsList variant="line"><TabsTrigger value="supplier">Suppliers</TabsTrigger><TabsTrigger value="product">Products</TabsTrigger><TabsTrigger value="purchase_order">Purchase orders</TabsTrigger><TabsTrigger value="purchase_order_line">Order lines</TabsTrigger></TabsList>
      </Tabs>
      <DataGrid cards caption="Custom fields" columns={columns} rows={defs.data} getRowId={(f) => f.id} loading={defs.isFetching} error={defs.error} onRetry={() => defs.refetch()} columnPicker={false}
        empty={<EmptyState title="No custom fields yet" hint="Add one to keep something Atlas does not track out of the box." />} />
      <FormDialog title={editing ? 'Edit field' : 'New field'} description={editing ? 'The key and type are fixed once a field exists.' : undefined} open={!!draft} onOpenChange={(o) => !o && setDraft(undefined)}
        onSubmit={() => draft && save.mutate(draft)} pending={save.isPending} error={save.error} submitLabel="Save field" disabled={!draft?.label.trim()}>
        {draft && (
          <div className="grid gap-4 sm:grid-cols-2">
            <Field label="Label" htmlFor="cf-label" hint="What people see in the form">
              <Input id="cf-label" value={draft.label} maxLength={80} required
                onChange={(e) => setDraft({ ...draft, label: e.target.value, key: keyTouched ? draft.key : keyFrom(e.target.value) })} />
            </Field>
            <Field label="Key" htmlFor="cf-new-key" hint="Used by the API and integrations">
              <Input id="cf-new-key" value={draft.key} maxLength={40} required readOnly={editing} pattern="[a-z][a-z0-9_]*" title="Lower-case letters, digits and underscores, starting with a letter"
                onChange={(e) => { setKeyTouched(true); setDraft({ ...draft, key: e.target.value }) }} />
            </Field>
            <Field label="Type">
              {editing ? <p className="flex h-9 items-center text-sm">{kindLabel(draft.kind)}</p>
                : <OptionSelect label="Type" className="w-full" value={draft.kind} onChange={(kind) => setDraft({ ...draft, kind })} options={KINDS} />}
            </Field>
            <Field label="Order" htmlFor="cf-order" hint="Smaller numbers come first"><Input id="cf-order" inputMode="numeric" pattern="[0-9]+" title="A whole number" value={draft.position} onChange={(e) => setDraft({ ...draft, position: e.target.value })} /></Field>
            {draft.kind === 'text' && <Field label="Longest text" htmlFor="cf-max" hint="Characters, up to 1000; default 200"><Input id="cf-max" inputMode="numeric" pattern="[0-9]+" title="A whole number" value={draft.maxLength} onChange={(e) => setDraft({ ...draft, maxLength: e.target.value })} /></Field>}
            {draft.kind === 'decimal' && <Field label="Decimal places" htmlFor="cf-scale" hint="0 to 6; default 2"><Input id="cf-scale" inputMode="numeric" pattern="[0-6]" title="A digit from 0 to 6" value={draft.scale} onChange={(e) => setDraft({ ...draft, scale: e.target.value })} /></Field>}
            {draft.kind === 'select' && <div className="sm:col-span-2"><Field label="Choices" htmlFor="cf-options" hint="One per line. A choice still used by a record cannot be removed."><Textarea id="cf-options" rows={4} value={draft.options} required onChange={(e) => setDraft({ ...draft, options: e.target.value })} /></Field></div>}
            <div className="flex items-center gap-2 sm:col-span-2">
              <Checkbox id="cf-required" checked={draft.required} onCheckedChange={(c) => setDraft({ ...draft, required: !!c })} />
              <Label htmlFor="cf-required" className="font-normal">Required when adding a new record</Label>
            </div>
          </div>
        )}
      </FormDialog>
    </div>
  )
}
