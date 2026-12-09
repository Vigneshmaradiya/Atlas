import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { Link, useParams } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { ErrorState, MessageStrip, Section } from '@/components/page'
import { RecordHeader } from '@/components/record'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { Textarea } from '@/components/ui/textarea'
import { formatDateTime } from '@/lib/format'
import { useMe } from '@/shell/me'

type Line = components['schemas']['DeliveryLine']

const COLUMNS: GridColumn<Line>[] = [
  { id: 'product', header: 'Product', value: (l) => l.product_name, render: (l) => <span>{l.product_name} <span className="font-mono text-xs text-muted-foreground">{l.sku}</span></span> },
  { id: 'qty', header: 'Quantity', kind: 'number', value: (l) => l.quantity },
]

export default function DeliveryDetail() {
  const { id = '' } = useParams()
  const { can } = useMe()
  const qc = useQueryClient()
  const [reversing, setReversing] = useState(false)
  const [reason, setReason] = useState('')
  const d = useQuery({ queryKey: ['delivery', id], queryFn: () => ok(api.GET('/deliveries/{id}', { params: { path: { id } } })) })
  const reverse = useMutation({
    mutationFn: () => ok(api.POST('/deliveries/{id}/reverse', { params: { path: { id } }, body: { reason } })),
    onSuccess: async () => {
      setReversing(false); setReason('')
      for (const key of ['delivery', 'deliveries', 'sales-orders', 'sales-order', 'stock']) await qc.invalidateQueries({ queryKey: [key] })
    },
  })
  if (d.isPending) return <div className="space-y-4" role="status" aria-label="Loading delivery"><Skeleton className="h-10 w-72" /><Skeleton className="h-64 w-full" /></div>
  if (d.error) return <ErrorState error={d.error} onRetry={() => d.refetch()} />
  const r = d.data
  return (
    <div className="space-y-6">
      <RecordHeader title={r.number}
        actions={can('delivery.reverse') && !r.reversal_reason && <Button variant="outline" onClick={() => { reverse.reset(); setReversing(true) }}>Reverse delivery</Button>}
        facts={[
          { label: 'Sales order', value: <Link className="underline-offset-4 hover:underline" to={`/sales-orders/${r.sales_order_id}`}>{r.order_number}</Link> },
          { label: 'Customer', value: r.customer_name },
          { label: 'Warehouse', value: r.warehouse_code },
          { label: 'Delivered', value: formatDateTime(r.delivered_at) },
        ]} />
      {r.reversal_reason && <MessageStrip tone="warning" title={`Reversed ${r.reversed_at ? formatDateTime(r.reversed_at) : ''}`}>{r.reversal_reason}. The stock went back into the warehouse.</MessageStrip>}
      {r.notes && <p className="rounded-lg bg-muted px-4 py-3 text-sm"><span className="text-muted-foreground">Notes </span>{r.notes}</p>}
      <Section title="Items" description="What left the warehouse.">
        <DataGrid caption="Delivery items" columns={COLUMNS} rows={r.lines} getRowId={(l) => l.sales_order_line_id} columnPicker={false} />
      </Section>
      <FormDialog title={`Reverse ${r.number}`} description="The stock goes back by a reversing movement and the order's quantities re-open. This can be done once."
        open={reversing} onOpenChange={setReversing} onSubmit={() => reverse.mutate()} pending={reverse.isPending} error={reverse.error} submitLabel="Reverse delivery">
        <Field label="Reason" htmlFor="reverse-reason" hint="1 to 500 characters.">
          <Textarea id="reverse-reason" value={reason} maxLength={500} required onChange={(e) => setReason(e.target.value)} />
        </Field>
      </FormDialog>
    </div>
  )
}
