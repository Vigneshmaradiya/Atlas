import { useQuery } from '@tanstack/react-query'
import { useParams } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { ErrorState, Section } from '@/components/page'
import { RecordHeader } from '@/components/record'
import { Skeleton } from '@/components/ui/skeleton'
import { formatDateTime } from '@/lib/format'

type Line = components['schemas']['TransferLine']

const COLUMNS: GridColumn<Line>[] = [
  { id: 'no', header: '#', kind: 'number', value: (l) => l.line_no },
  { id: 'product', header: 'Product', value: (l) => l.product_name, render: (l) => <span>{l.product_name} <span className="font-mono text-xs text-muted-foreground">{l.sku}</span></span> },
  { id: 'qty', header: 'Quantity', kind: 'number', value: (l) => `${l.quantity} ${l.unit_code}` },
]

export default function StockTransferDetail() {
  const { id = '' } = useParams()
  const t = useQuery({ queryKey: ['stock-transfer', id], queryFn: () => ok(api.GET('/stock-transfers/{id}', { params: { path: { id } } })) })
  if (t.isPending) return <div className="space-y-4" role="status" aria-label="Loading transfer"><Skeleton className="h-10 w-72" /><Skeleton className="h-64 w-full" /></div>
  if (t.error) return <ErrorState error={t.error} onRetry={() => t.refetch()} />
  const r = t.data
  return (
    <div className="space-y-6">
      <RecordHeader title={r.number}
        facts={[
          { label: 'Company', value: r.company_name },
          { label: 'From warehouse', value: r.from_warehouse_code },
          { label: 'To warehouse', value: r.to_warehouse_code },
          { label: 'Posted', value: formatDateTime(r.created_at) },
        ]} />
      {r.notes && <p className="rounded-lg bg-muted px-4 py-3 text-sm"><span className="text-muted-foreground">Notes </span>{r.notes}</p>}
      <Section title="Items" description={`${r.lines.length} ${r.lines.length === 1 ? 'line' : 'lines'}`}>
        <DataGrid caption="Transfer items" columns={COLUMNS} rows={r.lines} getRowId={(l) => String(l.line_no)} columnPicker={false} />
      </Section>
    </div>
  )
}
