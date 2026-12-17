import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { Link } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { allPages } from '@/api/all-pages'
import { SearchField } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { EmptyState, PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { useMe } from '@/shell/me'
import type { components } from '@/api/schema'

type Row = components['schemas']['TransferSummary']

const COLUMNS: GridColumn<Row>[] = [
  { id: 'number', header: 'Number', kind: 'mono', value: (r) => r.number, render: (r) => <Link className="font-medium underline-offset-4 hover:underline" to={`/stock-transfers/${r.id}`}>{r.number}</Link> },
  { id: 'company', header: 'Company', value: (r) => r.company_name },
  { id: 'from', header: 'From', value: (r) => r.from_warehouse_code },
  { id: 'to', header: 'To', value: (r) => r.to_warehouse_code },
  { id: 'lines', header: 'Lines', kind: 'number', value: (r) => r.line_count },
  { id: 'date', header: 'Posted', kind: 'date', value: (r) => r.created_at },
]

export default function StockTransfers() {
  const { can } = useMe()
  const [q, setQ] = useState('')
  const [offset, setOffset] = useState(0)
  const [limit, setLimit] = useState(25)
  const list = useQuery({
    queryKey: ['stock-transfers', q, offset, limit],
    placeholderData: keepPreviousData,
    queryFn: () => ok(api.GET('/stock-transfers', { params: { query: { q: q || undefined, limit, offset } } })),
  })
  const EXPORT_MAX = 5000
  const exportAll = async () => {
    const rows = await allPages<Row>((o) => ok(api.GET('/stock-transfers', { params: { query: { q: q || undefined, limit: 200, offset: o } } })), EXPORT_MAX)
    return { rows, truncated: rows.length >= EXPORT_MAX && (list.data?.total ?? 0) > EXPORT_MAX }
  }
  const reset = <T,>(set: (v: T) => void) => (v: T) => { set(v); setOffset(0) }
  return (
    <div className="space-y-6">
      <PageHeader title="Stock transfers" description="Stock moved between warehouses of one company. A transfer posts at once and cannot be edited; move it back to correct it."
        actions={can('stock.transfer') && <Button render={<Link to="/stock-transfers/new" />}>New transfer</Button>} />
      <DataGrid cards
        caption="Stock transfers"
        exportAll={exportAll}
        columns={COLUMNS}
        rows={list.data?.items}
        getRowId={(r) => r.id}
        loading={list.isFetching}
        error={list.error}
        onRetry={() => list.refetch()}
        page={list.data && { offset, limit, total: list.data.total }}
        onPageChange={setOffset}
        onLimitChange={reset(setLimit)}
        empty={<EmptyState title="No transfers yet" hint="Post one to move stock between warehouses." />}
        toolbar={<SearchField label="Search transfers" placeholder="Search number" value={q} onSearch={reset(setQ)} />}
      />
    </div>
  )
}
