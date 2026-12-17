import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { useParams } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { OptionSelect } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { ErrorState, Section, StatusBadge } from '@/components/page'
import { RecordHeader } from '@/components/record'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { formatDate, formatDateTime, formatQty } from '@/lib/format'
import { RelatedDocuments } from '@/components/related-documents'
import { useStockJournalDocs } from '@/components/stock-journals'
import { useMe } from '@/shell/me'
import { PrintButton, PrintSheet } from '@/components/print'
import { ProductCell } from '@/components/cells'

type Component = components['schemas']['ProductionOrderComponent']
type Completion = components['schemas']['Completion']
type Short = components['schemas']['ShortageRow']

export default function ProductionOrderDetail() {
  const { id = '' } = useParams()
  const qc = useQueryClient()
  const { can } = useMe()
  const [open, setOpen] = useState(false)
  const [quantity, setQuantity] = useState('')
  const [warehouseId, setWarehouseId] = useState('')

  const key = ['production-order', id]
  const q = useQuery({ queryKey: key, queryFn: () => ok(api.GET('/production-orders/{id}', { params: { path: { id } } })) })
  const short = useQuery({
    queryKey: ['production-shortages', id], enabled: !!q.data && ['draft', 'released', 'in_progress'].includes(q.data.order.status),
    queryFn: () => ok(api.GET('/production-shortages', { params: { query: { order_id: id } } })),
  })
  const warehouses = useQuery({ queryKey: ['warehouses'], queryFn: () => ok(api.GET('/warehouses')), enabled: open })
  const warehouseOptions = (warehouses.data ?? []).filter((w) => w.active && w.company_id === q.data?.order.company_id).map((w) => ({ value: w.id, label: `${w.name} (${w.code})` }))
  const journals = useStockJournalDocs('production_completion', (q.data?.completions ?? []).map((c) => c.id))
  const refresh = async () => {
    await qc.invalidateQueries({ queryKey: key })
    await qc.invalidateQueries({ queryKey: ['production-orders'] })
    await qc.invalidateQueries({ queryKey: ['production-shortages'] })
    await qc.invalidateQueries({ queryKey: ['stock'] })
    await qc.invalidateQueries({ queryKey: ['stock-journals'] })
  }
  const act = useMutation({
    mutationFn: (action: 'release' | 'cancel') => ok(api.POST(`/production-orders/{id}/${action}`, { params: { path: { id } } })),
    onSuccess: refresh,
  })
  const complete = useMutation({
    mutationFn: () => ok(api.POST('/production-orders/{id}/complete', { params: { path: { id } }, body: { quantity, receipt_warehouse_id: warehouseId || warehouseOptions[0]?.value || '' } })),
    onSuccess: async () => { setOpen(false); setQuantity(''); await refresh() },
  })
  const reverse = useMutation({
    mutationFn: (completionId: string) => ok(api.POST('/production-orders/{id}/completions/{completion_id}/reverse', { params: { path: { id, completion_id: completionId } }, body: {} })),
    onSuccess: refresh,
  })

  if (q.isPending) return <div className="space-y-4" role="status" aria-label="Loading production order"><Skeleton className="h-10 w-72" /><Skeleton className="h-64 w-full" /></div>
  if (q.error) return <ErrorState error={q.error} onRetry={() => q.refetch()} />
  const { order: o, components, completions } = q.data
  const canComplete = can('production_order.complete') && ['released', 'in_progress'].includes(o.status)

  const componentColumns: GridColumn<Component>[] = [
    { id: 'product', header: 'Component', value: (c) => c.product_name, render: (c) => <ProductCell name={c.product_name} sku={c.sku} /> },
    { id: 'per', header: 'Per unit', kind: 'number', value: (c) => `${c.quantity_per} ${c.unit_code}` },
    { id: 'scrap', header: 'Scrap %', kind: 'number', value: (c) => c.scrap_percent },
    { id: 'required', header: 'Required', kind: 'number', value: (c) => `${c.required} ${c.unit_code}` },
    { id: 'consumed', header: 'Consumed', kind: 'number', value: (c) => `${c.consumed} ${c.unit_code}` },
  ]
  const completionColumns: GridColumn<Completion>[] = [
    { id: 'seq', header: '#', kind: 'number', value: (c) => String(c.seq) },
    { id: 'qty', header: 'Quantity', kind: 'number', value: (c) => `${c.quantity} ${o.unit_code}` },
    { id: 'wh', header: 'Received at', kind: 'mono', value: (c) => c.receipt_warehouse_code },
    { id: 'at', header: 'When', value: (c) => formatDateTime(c.created_at) },
    { id: 'state', header: 'State', value: (c) => (c.reversed_at ? 'Reversed' : 'Posted') },
    ...(can('production_order.complete') ? [{ id: 'actions', header: '', value: () => '',
      render: (c: Completion) => c.reversed_at ? null : (
        <Button size="sm" variant="ghost" disabled={reverse.isPending} aria-label={`Reverse completion ${c.seq}`} onClick={() => reverse.mutate(c.id)}>Reverse</Button>) } satisfies GridColumn<Completion>] : []),
  ]
  const shortColumns: GridColumn<Short>[] = [
    { id: 'product', header: 'Component', value: (s) => s.product_name, render: (s) => <ProductCell name={s.product_name} sku={s.sku} /> },
    { id: 'remaining', header: 'Still needed', kind: 'number', value: (s) => `${s.remaining} ${s.unit_code}` },
    { id: 'free', header: 'Free stock', kind: 'number', value: (s) => `${s.free} ${s.unit_code}` },
    { id: 'short', header: 'Short by', kind: 'number', value: (s) => `${s.shortage} ${s.unit_code}` },
  ]

  return (
    <div className="space-y-6">
      <RecordHeader title={o.number} meta={<StatusBadge status={o.status} />}
        actions={<>
          <PrintButton label={`Production order ${o.number}`} />
          {o.status === 'draft' && can('production_order.release') && <Button disabled={act.isPending} onClick={() => act.mutate('release')}>Release</Button>}
          {canComplete && <Button onClick={() => { complete.reset(); setOpen(true) }}>Complete</Button>}
          {['draft', 'released'].includes(o.status) && can('production_order.write') && <Button variant="outline" disabled={act.isPending} onClick={() => act.mutate('cancel')}>Cancel order</Button>}
        </>}
        facts={[
          { label: 'Product', value: `${o.product_name} (${o.sku})` },
          { label: 'Planned', value: `${formatQty(o.quantity_planned)} ${o.unit_code}` },
          { label: 'Produced', value: `${formatQty(o.quantity_produced)} ${o.unit_code}` },
          { label: 'Bill of materials', value: `Version ${o.bom_version}` },
          { label: 'Component warehouse', value: o.warehouse_code },
          { label: 'Due', value: o.due_date ? formatDate(o.due_date) : 'Not set' },
        ]} />
      {act.error && <p role="alert" className="text-sm text-destructive">{act.error.message}</p>}
      {reverse.error && <p role="alert" className="text-sm text-destructive">{reverse.error.message}</p>}
      {short.data && short.data.length > 0 && (
        <Section title="Component shortages" description="Not covered by free stock in the component warehouse.">
          <DataGrid caption="Component shortages" columns={shortColumns} rows={short.data} getRowId={(s) => s.product_id} columnPicker={false} />
        </Section>
      )}
      <Section title="Components" description="From the bill of materials copied onto this order.">
        <DataGrid caption="Components" columns={componentColumns} rows={components} getRowId={(c) => c.product_id} columnPicker={false} />
      </Section>
      <Section title="Completions" description="Each one took components out and received the finished product. Reversing writes opposite stock movements.">
        <DataGrid caption="Completions" columns={completionColumns} rows={completions} getRowId={(c) => c.id} columnPicker={false} />
      </Section>
      <RelatedDocuments after={journals} />
      <PrintSheet docType="production_order" title="Production order" number={o.number} date={o.due_date ? `Due ${o.due_date}` : undefined}
        parties={[{ label: 'Product', lines: [`${o.product_name} (${o.sku})`, `Planned ${o.quantity_planned} ${o.unit_code}`] }]}
        facts={[['Status', o.status], ['Bill of materials', `Version ${o.bom_version}`], ['Component warehouse', o.warehouse_code], ['Produced', `${o.quantity_produced} ${o.unit_code}`]]}
        columns={[{ header: 'Component' }, { header: 'Per unit', align: 'right' }, { header: 'Scrap %', align: 'right' }, { header: 'Required', align: 'right' }, { header: 'Consumed', align: 'right' }]}
        rows={components.map((c) => [`${c.product_name} (${c.sku})`, `${c.quantity_per} ${c.unit_code}`, c.scrap_percent, `${c.required} ${c.unit_code}`, `${c.consumed} ${c.unit_code}`])}
        signatures={['Planner', 'Supervisor']} />
      <FormDialog title="Complete production" description="Takes the components out of the component warehouse and receives the finished product, all or nothing. Partial quantities are allowed."
        open={open} onOpenChange={setOpen} onSubmit={() => complete.mutate()} pending={complete.isPending} error={complete.error} submitLabel="Complete" disabled={!warehouseOptions.length}>
        <Field label="Quantity produced" htmlFor="pc-qty" hint={`At most ${(Number(o.quantity_planned) - Number(o.quantity_produced)).toString()} ${o.unit_code} are left.`}><Input id="pc-qty" inputMode="decimal" pattern="[0-9]+(\.[0-9]{1,4})?" required value={quantity} onChange={(e) => setQuantity(e.target.value)} /></Field>
        <Field label="Receive at"><OptionSelect label="Receive at" className="w-full" value={warehouseId || warehouseOptions[0]?.value || ''} onChange={setWarehouseId} options={warehouseOptions} /></Field>
      </FormDialog>
    </div>
  )
}
