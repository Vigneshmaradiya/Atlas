import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { Link } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { allPages } from '@/api/all-pages'
import { SearchField } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { EmptyState, PageHeader, StatusBadge } from '@/components/page'
import { StatusTabs } from '@/components/status-tabs'
import { Button } from '@/components/ui/button'
import { useMe } from '@/shell/me'
import type { components } from '@/api/schema'

type Row = components['schemas']['CountSummary']
const STATUSES = ['open', 'posted', 'cancelled']
const label = (s: string) => s.charAt(0).toUpperCase() + s.slice(1)

const COLUMNS: GridColumn<Row>[] = [
  { id: 'number', header: 'Number', kind: 'mono', value: (r) => r.number, render: (r) => <Link className="font-medium underline-offset-4 hover:underline" to={`/stock-counts/${r.id}`}>{r.number}</Link> },
  { id: 'company', header: 'Company', value: (r) => r.company_name },
  { id: 'warehouse', header: 'Warehouse', value: (r) => r.warehouse_code },
  { id: 'lines', header: 'Lines', kind: 'number', value: (r) => r.line_count },
  { id: 'opened', header: 'Opened', kind: 'date', value: (r) => r.created_at },
  { id: 'status', header: 'Status', value: (r) => r.status, render: (r) => <StatusBadge status={r.status} /> },
]

export default function StockCounts() {
  const { can } = useMe()
  const [q, setQ] = useState('')
  const [status, setStatus] = useState('')
  const [offset, setOffset] = useState(0)
  const [limit, setLimit] = useState(25)
  const list = useQuery({
    queryKey: ['stock-counts', q, status, offset, limit],
    placeholderData: keepPreviousData,
    queryFn: () => ok(api.GET('/stock-counts', { params: { query: { q: q || undefined, status: status || undefined, limit, offset } } })),
  })
  const EXPORT_MAX = 5000
  const exportAll = async () => {
    const rows = await allPages<Row>((o) => ok(api.GET('/stock-counts', { params: { query: { q: q || undefined, status: status || undefined, limit: 200, offset: o } } })), EXPORT_MAX)
    return { rows, truncated: rows.length >= EXPORT_MAX && (list.data?.total ?? 0) > EXPORT_MAX }
  }
  const tabs = [{ value: '', label: 'All' }, ...STATUSES.map((s) => ({ value: s, label: label(s) }))]
  const reset = <T,>(set: (v: T) => void) => (v: T) => { set(v); setOffset(0) }
  return (
    <div className="space-y-6">
      <PageHeader title="Stock counts" description="Count what is on the shelf, then post the differences. Someone other than the person who opened a count posts it."
        actions={can('stock.count') && <Button render={<Link to="/stock-counts/new" />}>New count</Button>} />
      <DataGrid cards
        caption="Stock counts"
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
        empty={<EmptyState title="No counts match" hint="Open one to count a warehouse." />}
        tabs={<StatusTabs label="Count status" tabs={tabs} value={status} onChange={reset(setStatus)} />}
        toolbar={<SearchField label="Search counts" placeholder="Search number" value={q} onSearch={reset(setQ)} />}
      />
    </div>
  )
}
