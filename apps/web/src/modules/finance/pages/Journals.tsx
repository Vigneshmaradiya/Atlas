import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { Link } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { EmptyState, PageHeader, StatusBadge } from '@/components/page'
import { StatusTabs } from '@/components/status-tabs'
import { Button } from '@/components/ui/button'
import { useMe } from '@/shell/me'
import { useCompany } from '../CompanyPicker'

type Row = components['schemas']['EntryHeader']

const COLUMNS: GridColumn<Row>[] = [
  { id: 'number', header: 'Number', kind: 'mono', value: (r) => r.number, render: (r) => <Link className="font-medium underline-offset-4 hover:underline" to={`/journal-entries/${r.id}`}>{r.number}</Link> },
  { id: 'date', header: 'Date', kind: 'date', value: (r) => r.entry_date },
  { id: 'memo', header: 'Memo', value: (r) => r.memo ?? '' },
  { id: 'total', header: 'Amount', kind: 'amount', value: (r) => `${r.total} ${r.currency}` },
  { id: 'status', header: 'Status', value: (r) => r.status, render: (r) => <StatusBadge status={r.status} /> },
]

export default function Journals() {
  const { can } = useMe()
  const { companyId, picker } = useCompany()
  const [status, setStatus] = useState('')
  const [offset, setOffset] = useState(0)
  const [limit, setLimit] = useState(25)
  const list = useQuery({
    queryKey: ['journal-entries', companyId, status, offset, limit], enabled: !!companyId, placeholderData: keepPreviousData,
    queryFn: () => ok(api.GET('/journal-entries', { params: { query: { company_id: companyId, status: status || undefined, limit, offset } } })),
  })
  const tabs = [{ value: '', label: 'All' }, { value: 'draft', label: 'Draft' }, { value: 'posted', label: 'Posted' }]
  return (
    <div className="space-y-6">
      <PageHeader title="Journal entries" description="Balanced debits and credits in one currency. A draft is posted by someone other than its creator and cannot change afterwards; a mistake is corrected by a reversing entry."
        actions={<>{picker}{can('journal.write') && <Button render={<Link to="/journal-entries/new" />}>New entry</Button>}</>} />
      <DataGrid cards caption="Journal entries" columns={COLUMNS} rows={list.data?.items} getRowId={(r) => r.id} loading={list.isFetching} error={list.error} onRetry={() => list.refetch()}
        page={list.data && { offset, limit, total: list.data.total }} onPageChange={setOffset} onLimitChange={(l) => { setLimit(l); setOffset(0) }}
        empty={<EmptyState title="No journal entries" hint="Write a draft entry to start the ledger." />}
        tabs={<StatusTabs label="Entry status" tabs={tabs} value={status} onChange={(s) => { setStatus(s); setOffset(0) }} />} />
    </div>
  )
}
