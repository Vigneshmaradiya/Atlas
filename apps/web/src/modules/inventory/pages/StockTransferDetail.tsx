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
import { formatDate, formatDateTime, formatQty } from '@/lib/format'
import { ProductCell } from '@/components/cells'
import { PrintButton, PrintSheet } from '@/components/print'
import { useDocumentSigners } from '@/lib/signers'

type Line = components['schemas']['TransferLine']

const COLUMNS: GridColumn<Line>[] = [
  { id: 'no', header: '#', kind: 'number', value: (l) => l.line_no },
  { id: 'product', header: 'Product', value: (l) => l.product_name, render: (l) => <ProductCell name={l.product_name} sku={l.sku} /> },
  { id: 'qty', header: 'Quantity', kind: 'number', value: (l) => `${l.quantity} ${l.unit_code}` },
]

export default function StockTransferDetail() {
  const { id = '' } = useParams()
  const { signatures } = useDocumentSigners('stock-transfer', id, [{ label: 'Prepared and posted by', action: 'prepared' }])
  const t = useQuery({ queryKey: ['stock-transfer', id], queryFn: () => ok(api.GET('/stock-transfers/{id}', { params: { path: { id } } })) })
  if (t.isPending) return <div className="space-y-4" role="status" aria-label="Loading transfer"><Skeleton className="h-10 w-72" /><Skeleton className="h-64 w-full" /></div>
  if (t.error) return <ErrorState error={t.error} onRetry={() => t.refetch()} />
  const r = t.data
  return (
    <div className="space-y-6">
      <RecordHeader title={r.number} actions={<PrintButton label={`Stock transfer ${r.number}`} />}
        facts={[
          { label: 'Company', value: r.company_name },
          { label: 'From warehouse', value: r.from_warehouse_code },
          { label: 'To warehouse', value: r.to_warehouse_code },
          { label: 'Posted', value: formatDateTime(r.created_at) },
        ]} />
      {r.notes && <p className="rounded-card bg-muted px-5 py-3 text-sm"><span className="text-muted-foreground">Notes </span>{r.notes}</p>}
      <Section title="Items" description={`${r.lines.length} ${r.lines.length === 1 ? 'line' : 'lines'}`}>
        <DataGrid caption="Transfer items" columns={COLUMNS} rows={r.lines} getRowId={(l) => String(l.line_no)} columnPicker={false} />
      </Section>
      <PrintSheet docType="stock_transfer" title="Stock transfer" number={r.number} date={formatDate(r.created_at)}
        parties={[{ label: 'From', lines: [r.from_warehouse_code] }, { label: 'To', lines: [r.to_warehouse_code] }]}
        facts={[['Company', r.company_name]]}
        columns={[{ header: '#' }, { header: 'Product' }, { header: 'Quantity', align: 'right' }]}
        rows={r.lines.map((l) => [l.line_no, `${l.product_name} (${l.sku})`, `${formatQty(l.quantity)} ${l.unit_code}`])}
        notes={r.notes} signatures={signatures} />
    </div>
  )
}
