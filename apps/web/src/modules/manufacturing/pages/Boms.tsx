import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { allPages } from '@/api/all-pages'
import type { components } from '@/api/schema'
import { OptionSelect } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { EmptyState, PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { useMe } from '@/shell/me'
import { ProductCell } from '@/components/cells'
import { EntityCell } from '@/components/cells'

type Header = components['schemas']['BomHeader']
const QTY = '[0-9]+(\\.[0-9]{1,4})?'
const blank = { component: '', per: '', scrap: '' }

/** A BOM is immutable: saving again for the same product adds the next version, and the highest version is current. */
export default function Boms() {
  const qc = useQueryClient()
  const { can } = useMe()
  const [open, setOpen] = useState(false)
  const [product, setProduct] = useState('')
  const [note, setNote] = useState('')
  const [lines, setLines] = useState([blank])
  const [shown, setShown] = useState<string | null>(null)

  const list = useQuery({ queryKey: ['boms'], queryFn: () => ok(api.GET('/boms')) })
  const products = useQuery({
    queryKey: ['products', 'options'], enabled: open,
    queryFn: () => allPages((o) => ok(api.GET('/products', { params: { query: { limit: 200, offset: o, sort: 'name' } } }))),
  })
  const detail = useQuery({
    queryKey: ['bom', shown], enabled: !!shown,
    queryFn: () => ok(api.GET('/boms/{id}', { params: { path: { id: shown ?? '' } } })),
  })
  const options = (products.data ?? []).filter((p) => p.active).map((p) => ({ value: p.id, label: `${p.name} (${p.sku}, ${p.unit_code})` }))
  const save = useMutation({
    mutationFn: () => ok(api.POST('/boms', { body: {
      product_id: product || options[0]?.value || '', note: note || null,
      lines: lines.map((l) => ({ component_product_id: l.component || options[0]?.value || '', quantity_per: l.per, scrap_percent: l.scrap || null })),
    } })),
    onSuccess: async (b) => {
      toast.success(`Bill of materials version ${b.header.version} saved`)
      setOpen(false)
      await qc.invalidateQueries({ queryKey: ['boms'] })
    },
  })
  const setLine = (i: number, patch: Partial<typeof blank>) => setLines((ls) => ls.map((x, j) => (j === i ? { ...x, ...patch } : x)))

  const columns: GridColumn<Header>[] = [
    { id: 'product', header: 'Finished product', value: (b) => b.product_name, render: (b) => <ProductCell name={b.product_name} sku={b.sku} /> },
    { id: 'ver', header: 'Version', kind: 'number', value: (b) => String(b.version) },
    { id: 'current', header: 'Current', value: (b) => (b.current ? 'Current' : 'Superseded') },
    { id: 'lines', header: 'Components', kind: 'number', value: (b) => String(b.line_count) },
    { id: 'note', header: 'Note', value: (b) => b.note ?? '' },
    { id: 'open', header: '', value: () => '', render: (b) => <Button size="sm" variant="ghost" aria-label={`Show version ${b.version} of ${b.sku}`} onClick={() => setShown(b.id)}>View</Button> },
  ]

  return (
    <div className="space-y-6">
      <PageHeader title="Bills of materials" description="What goes into one unit of a finished product. Saving again adds a new version; production orders use the highest version unless told otherwise. Earlier versions are kept."
        actions={can('bom.write') && <Button onClick={() => { save.reset(); setLines([blank]); setOpen(true) }}>New BOM version</Button>} />
      <DataGrid cards caption="Bills of materials" columns={columns} rows={list.data} getRowId={(b) => b.id} loading={list.isFetching} error={list.error} onRetry={() => list.refetch()}
        empty={<EmptyState title="No bills of materials yet" hint="Add one for a finished product, then plan production orders from it." />} />
      {detail.data && (
        <section aria-label="BOM components" className="space-y-1 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4 text-sm">
          <h2 className="text-base font-semibold">{detail.data.header.sku}, version {detail.data.header.version}</h2>
          <ul>{detail.data.lines.map((l) => (
            <li key={l.component_product_id}><EntityCell codeFirst code={l.sku} name={l.product_name} />: <span className="tabular-nums font-semibold">{l.quantity_per}</span> {l.unit_code}, scrap {l.scrap_percent}%</li>
          ))}</ul>
        </section>
      )}
      <FormDialog title="New BOM version" description="Quantities are per ONE finished unit, in each component's own unit." open={open} onOpenChange={setOpen} onSubmit={() => save.mutate()} pending={save.isPending} error={save.error} submitLabel="Save BOM" disabled={options.length < 2} wide>
        <Field label="Finished product"><OptionSelect label="Finished product" className="w-full" value={product || options[0]?.value || ''} onChange={setProduct} options={options} /></Field>
        <Field label="Note" htmlFor="bom-note"><Input id="bom-note" maxLength={200} value={note} onChange={(e) => setNote(e.target.value)} /></Field>
        {lines.map((l, i) => (
          <div key={i} className="grid grid-cols-[minmax(0,1fr)_7rem_7rem] gap-2">
            <OptionSelect label={`Component ${i + 1}`} className="w-full" value={l.component || options[0]?.value || ''} onChange={(v) => setLine(i, { component: v })} options={options} />
            <Input aria-label={`Quantity per ${i + 1}`} required placeholder="Quantity" inputMode="decimal" pattern={QTY} value={l.per} onChange={(e) => setLine(i, { per: e.target.value })} />
            <Input aria-label={`Scrap percent ${i + 1}`} placeholder="Scrap %" inputMode="decimal" pattern={QTY} value={l.scrap} onChange={(e) => setLine(i, { scrap: e.target.value })} />
          </div>
        ))}
        <Button type="button" variant="outline" size="sm" onClick={() => setLines((ls) => [...ls, blank])}>Add component</Button>
      </FormDialog>
    </div>
  )
}
