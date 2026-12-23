import { useQuery } from '@tanstack/react-query'
import { useMemo } from 'react'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { DataGrid } from '@/components/data-grid/DataGrid'
import { WorkerWarning } from '@/components/email-document'
import { emailColumns } from '@/lib/email-columns'
import { EmptyState, PageHeader } from '@/components/page'

export default function EmailLog() {
  const q = useQuery({
    queryKey: ['emails', 'log'], queryFn: () => ok(api.GET('/email/messages', { params: { query: { limit: 200 } } })),
    refetchInterval: (s) => (s.state.data?.some((m) => m.status === 'queued') ? 3000 : false),
  })
  const columns = useMemo(() => emailColumns(true), [])
  return (
    <div className="space-y-6">
      <PageHeader title="Sent e-mails" description="Every document e-mail of the organisation: who sent it, to whom, when, and whether the mail server accepted it. The newest 200." />
      <WorkerWarning />
      <DataGrid cards caption="Sent e-mails" columns={columns} rows={q.data} getRowId={(m) => m.id} loading={q.isFetching} error={q.error} onRetry={() => q.refetch()} columnPicker={false}
        empty={<EmptyState title="Nothing sent yet" hint="E-mails sent from a purchase order, quotation, sales order or invoice appear here." />} />
    </div>
  )
}
