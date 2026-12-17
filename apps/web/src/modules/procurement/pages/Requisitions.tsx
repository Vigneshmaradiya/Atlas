import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { Link } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { allPages } from '@/api/all-pages'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { EmptyState, PageHeader, StatusBadge } from '@/components/page'
import { Button } from '@/components/ui/button'
import { SearchField } from '@/components/controls'
import { StatusTabs } from '@/components/status-tabs'
import { useMe } from '@/shell/me'
import type { components } from '@/api/schema'
import { GuidePanel } from '@/components/guide'
import { requisitions as guide } from '@/help/lists'

type Row = components['schemas']['RequisitionSummary']
const STATUSES = ['draft', 'submitted', 'approved', 'rejected', 'converted', 'cancelled']
const label = (s: string) => s.charAt(0).toUpperCase() + s.slice(1)

const COLUMNS: GridColumn<Row>[] = [
  { id: 'number', header: 'Number', kind: 'mono', value: (r) => r.number, render: (r) => <Link className="font-medium underline-offset-4 hover:underline" to={`/requisitions/${r.id}`}>{r.number}</Link> },
  { id: 'company', header: 'Company', value: (r) => r.company_name },
  { id: 'warehouse', header: 'Deliver to', value: (r) => r.warehouse_code },
  { id: 'lines', header: 'Lines', kind: 'number', value: (r) => r.line_count },
  { id: 'needed', header: 'Needed by', kind: 'date', value: (r) => r.needed_by ?? '' },
  { id: 'status', header: 'Status', value: (r) => r.status, render: (r) => <StatusBadge status={r.status} /> },
]

export default function Requisitions() {
  const { can } = useMe()
  const [q, setQ] = useState('')
  const [status, setStatus] = useState('')
  const [offset, setOffset] = useState(0)
  const [limit, setLimit] = useState(25)
  const list = useQuery({
    queryKey: ['requisitions', q, status, offset, limit],
    placeholderData: keepPreviousData,
    queryFn: () => ok(api.GET('/purchase-requisitions', { params: { query: { q: q || undefined, status: status || undefined, limit, offset } } })),
  })
  const EXPORT_MAX = 5000
  const exportAll = async () => {
    const rows = await allPages<Row>((o) => ok(api.GET('/purchase-requisitions', { params: { query: { q: q || undefined, status: status || undefined, limit: 200, offset: o } } })), EXPORT_MAX)
    return { rows, truncated: rows.length >= EXPORT_MAX && (list.data?.total ?? 0) > EXPORT_MAX }
  }
  const tabs = [{ value: '', label: 'All' }, ...STATUSES.map((s) => ({ value: s, label: label(s) }))]
  const reset = <T,>(set: (v: T) => void) => (v: T) => { set(v); setOffset(0) }

  return (
    <div className="space-y-6">
      <PageHeader title="Requisitions" description="Internal requests to buy. An approved one becomes a purchase order."
        actions={can('requisition.write') && <Button render={<Link to="/requisitions/new" />}>New requisition</Button>} />
      <GuidePanel topic={guide} />
      <DataGrid cards
        caption="Requisitions"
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
        empty={q || status ? <EmptyState title="No requisitions match" hint="Try a different search or another status tab." />
          : <EmptyState title="No requisitions yet" hint="A requisition is an internal request to buy. Once it is approved you convert it into a purchase order." action={can('requisition.write') ? <Button variant="outline" render={<Link to="/requisitions/new" />}>Create the first requisition</Button> : undefined} />}
        tabs={<StatusTabs label="Requisition status" tabs={tabs} value={status} onChange={reset(setStatus)} />}
        toolbar={<SearchField label="Search requisitions" placeholder="Search number" value={q} onSearch={reset(setQ)} />}
      />
    </div>
  )
}
