import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { useParams } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { ErrorState, MessageStrip, Section, StatusBadge } from '@/components/page'
import { RecordHeader } from '@/components/record'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { formatDate, formatDateTime, formatQty } from '@/lib/format'
import { useMe } from '@/shell/me'
import { ProductCell } from '@/components/cells'
import { PrintButton, PrintSheet } from '@/components/print'
import { useDocumentSigners } from '@/lib/signers'

type Line = components['schemas']['CountLine']

/** counted - expected, as text; empty until a figure is entered. Display only: the server does the real sum. */
function variance(l: Line, entered: string | undefined) {
  const raw = entered ?? l.counted_quantity ?? ''
  const n = Number(raw)
  if (raw === '' || Number.isNaN(n)) return ''
  const v = Math.round((n - Number(l.expected_quantity)) * 10000) / 10000
  return v > 0 ? `+${v}` : String(v)
}

export default function StockCountDetail() {
  const { id = '' } = useParams()
  const qc = useQueryClient()
  const { can } = useMe()
  const [entered, setEntered] = useState<Record<string, string>>({})
  const { signatures } = useDocumentSigners('stock-count', id, [{ label: 'Counted by', action: 'prepared' }, { label: 'Posted by', action: 'posted' }])
  const count = useQuery({ queryKey: ['stock-count', id], queryFn: () => ok(api.GET('/stock-counts/{id}', { params: { path: { id } } })) })
  const refresh = async () => {
    setEntered({})
    await qc.invalidateQueries({ queryKey: ['stock-count', id] })
    await qc.invalidateQueries({ queryKey: ['stock-counts'] })
    await qc.invalidateQueries({ queryKey: ['stock'] })
  }
  const save = useMutation({
    mutationFn: () => ok(api.PUT('/stock-counts/{id}', {
      params: { path: { id } },
      body: { counts: Object.entries(entered).map(([line_id, q]) => ({ line_id, counted_quantity: q === '' ? null : q })), remove: [] },
    })),
    onSuccess: refresh,
  })
  const remove = useMutation({
    mutationFn: (line: string) => ok(api.PUT('/stock-counts/{id}', { params: { path: { id } }, body: { counts: [], remove: [line] } })),
    onSuccess: refresh,
  })
  const act = useMutation({
    mutationFn: (action: 'post' | 'cancel') => ok(api.POST(`/stock-counts/{id}/${action}`, { params: { path: { id } } })),
    onSuccess: refresh,
  })

  if (count.isPending) return <div className="space-y-4" role="status" aria-label="Loading count"><Skeleton className="h-10 w-72" /><Skeleton className="h-64 w-full" /></div>
  if (count.error) return <ErrorState error={count.error} onRetry={() => count.refetch()} />
  const c = count.data
  const isOpen = c.status === 'open'
  const dirty = Object.keys(entered).length > 0
  const busy = save.isPending || remove.isPending || act.isPending
  const error = save.error ?? remove.error ?? act.error

  const columns: GridColumn<Line>[] = [
    { id: 'no', header: '#', kind: 'number', value: (l) => l.line_no },
    { id: 'product', header: 'Product', value: (l) => l.product_name, render: (l) => <ProductCell name={l.product_name} sku={l.sku} /> },
    { id: 'expected', header: 'Books say', kind: 'number', value: (l) => `${l.expected_quantity} ${l.unit_code}` },
    { id: 'counted', header: 'Counted', kind: 'number', value: (l) => l.counted_quantity ?? '',
      render: (l) => isOpen && can('stock.count')
        ? <Input className="w-28" aria-label={`Counted ${l.line_no}`} inputMode="decimal" pattern="[0-9]+(\.[0-9]{1,4})?" placeholder="Count"
            value={entered[l.id] ?? l.counted_quantity ?? ''} onChange={(e) => setEntered((m) => ({ ...m, [l.id]: e.target.value }))} />
        : <span>{l.counted_quantity ?? 'Not counted'}</span> },
    { id: 'variance', header: 'Difference', kind: 'number', value: (l) => variance(l, entered[l.id]) },
    ...(isOpen && can('stock.count') ? [{ id: 'remove', header: '', value: () => '',
      render: (l: Line) => <Button size="sm" variant="ghost" disabled={busy} aria-label={`Remove line ${l.line_no}`} onClick={() => remove.mutate(l.id)}>Remove</Button> } satisfies GridColumn<Line>] : []),
  ]

  return (
    <div className="space-y-6">
      <RecordHeader title={<>{c.number} <StatusBadge status={c.status} /></>}
        actions={<>
          <PrintButton label={`Stock count ${c.number}`} />
          {isOpen && <>
          {can('stock.count') && <Button variant="outline" onClick={() => save.mutate()} disabled={busy || !dirty}>Save counts</Button>}
          {can('stock.post_count') && <Button onClick={() => act.mutate('post')} disabled={busy || dirty}>Post differences</Button>}
          {can('stock.count') && <Button variant="outline" onClick={() => act.mutate('cancel')} disabled={busy}>Cancel count</Button>}
        </>}
        </>}
        facts={[
          { label: 'Company', value: c.company_name },
          { label: 'Warehouse', value: c.warehouse_code },
          { label: 'Opened', value: formatDateTime(c.created_at) },
          ...(c.posted_at ? [{ label: 'Posted', value: formatDateTime(c.posted_at) }] : []),
        ]} />
      {c.reason && <p className="rounded-card bg-muted px-5 py-3 text-sm"><span className="text-muted-foreground">Reason </span>{c.reason}</p>}
      {isOpen && dirty && <MessageStrip tone="warning" title="Unsaved counts">Save the counts before posting.</MessageStrip>}
      {error && <p role="alert" className="text-sm text-destructive">{error.message}</p>}
      <Section title="Items" description={`${c.lines.length} ${c.lines.length === 1 ? 'line' : 'lines'}. Differences are added to the stock that is there when the count is posted.`}>
        <DataGrid caption="Count items" columns={columns} rows={c.lines} getRowId={(l) => l.id} columnPicker={false} />
      </Section>
      <PrintSheet docType="stock_count" title="Stock count" number={c.number} date={formatDate(c.created_at)}
        facts={[['Company', c.company_name], ['Warehouse', c.warehouse_code], ['Status', c.status], ['Posted', c.posted_at ? formatDateTime(c.posted_at) : null]]}
        columns={[{ header: '#' }, { header: 'Product' }, { header: 'Books say', align: 'right' }, { header: 'Counted', align: 'right' }, { header: 'Difference', align: 'right' }]}
        rows={c.lines.map((l) => [l.line_no, `${l.product_name} (${l.sku})`, `${formatQty(l.expected_quantity)} ${l.unit_code}`, l.counted_quantity == null ? '' : `${formatQty(l.counted_quantity)} ${l.unit_code}`, variance(l, undefined)])}
        notes={c.reason} signatures={signatures} />
    </div>
  )
}
