import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { Link } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { EmptyState, PageHeader } from '@/components/page'

type Item = components['schemas']['InboxItem']

const COLUMNS: GridColumn<Item>[] = [
  { id: 'number', header: 'Order', kind: 'mono', sortable: true, value: (o) => o.number, render: (o) => <Link className="font-medium underline-offset-4 hover:underline" to={`/purchase-orders/${o.id}`}>{o.number}</Link> },
  { id: 'supplier', header: 'Supplier', sortable: true, value: (o) => o.supplier_name },
  { id: 'date', header: 'Order date', kind: 'date', sortable: true, value: (o) => o.order_date },
  { id: 'step', header: 'Your step', value: (o) => (o.step_no ? `Step ${o.step_no}` : 'Final sign-off'), render: (o) => (
    <span>{o.step_no ? `Step ${o.step_no}` : 'Final sign-off'}{o.step_role && <span className="block text-xs text-muted-foreground">as {o.step_role}</span>}</span>) },
  { id: 'total', header: 'Total (incl. tax)', kind: 'money', sortable: true, value: (o) => o.total, currency: (o) => o.currency },
]

/** Orders this person can decide right now. The server applies the approval policy, so nothing here guesses at it. */
export default function Inbox() {
  const [offset, setOffset] = useState(0)
  const [limit, setLimit] = useState(25)
  const inbox = useQuery({ queryKey: ['approvals-inbox', offset, limit], placeholderData: keepPreviousData,
    queryFn: () => ok(api.GET('/approvals/inbox', { params: { query: { limit, offset } } })) })
  return (
    <div className="space-y-6">
      <PageHeader title="My inbox" description="Purchase orders waiting for your approval, oldest first." />
      <DataGrid cards caption="Orders awaiting your approval" columns={COLUMNS} rows={inbox.data?.items} getRowId={(o) => o.id} loading={inbox.isFetching} error={inbox.error}
        onRetry={() => inbox.refetch()} columnPicker={false}
        page={inbox.data && { offset, limit, total: inbox.data.total }} onPageChange={setOffset} onLimitChange={(n) => { setLimit(n); setOffset(0) }}
        empty={<EmptyState title="Nothing is waiting for you" hint="Orders you can approve appear here. Orders you created are never listed." />} />
    </div>
  )
}
