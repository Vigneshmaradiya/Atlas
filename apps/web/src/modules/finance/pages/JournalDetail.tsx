import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Link, useNavigate, useParams } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { ErrorState, Section, StatusBadge } from '@/components/page'
import { RecordHeader } from '@/components/record'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { formatAmount, formatDate, formatDateTime } from '@/lib/format'
import { useMe } from '@/shell/me'
import { PrintButton, PrintSheet } from '@/components/print'
import { EntityCell } from '@/components/cells'
import { useDocumentSigners } from '@/lib/signers'

type Line = components['schemas']['EntryLine']

const COLUMNS: GridColumn<Line>[] = [
  { id: 'no', header: '#', kind: 'number', value: (l) => l.line_no },
  { id: 'account', header: 'Account', value: (l) => `${l.account_code} ${l.account_name}`, render: (l) => <EntityCell codeFirst code={l.account_code} name={l.account_name} /> },
  { id: 'debit', header: 'Debit', kind: 'amount', value: (l) => (Number(l.debit) > 0 ? l.debit : '') },
  { id: 'credit', header: 'Credit', kind: 'amount', value: (l) => (Number(l.credit) > 0 ? l.credit : '') },
  { id: 'desc', header: 'Description', value: (l) => l.description ?? '' },
]

export default function JournalDetail() {
  const { id = '' } = useParams()
  const qc = useQueryClient()
  const navigate = useNavigate()
  const { can } = useMe()
  const { signatures } = useDocumentSigners('journal', id, [{ label: 'Prepared by', action: 'prepared' }, { label: 'Posted by', action: 'posted' }, { label: 'Reversed by', action: 'reversed', optional: true }])
  const q = useQuery({ queryKey: ['journal-entry', id], queryFn: () => ok(api.GET('/journal-entries/{id}', { params: { path: { id } } })) })
  const refresh = async () => { await qc.invalidateQueries({ queryKey: ['journal-entry', id] }); await qc.invalidateQueries({ queryKey: ['journal-entries'] }) }
  const post = useMutation({ mutationFn: () => ok(api.POST('/journal-entries/{id}/post', { params: { path: { id } } })), onSuccess: refresh })
  const reverse = useMutation({
    mutationFn: () => ok(api.POST('/journal-entries/{id}/reverse', { params: { path: { id } }, body: {} })),
    onSuccess: async (e) => { await refresh(); navigate(`/journal-entries/${e.header.id}`) },
  })
  if (q.isPending) return <div className="space-y-4" role="status" aria-label="Loading entry"><Skeleton className="h-10 w-72" /><Skeleton className="h-64 w-full" /></div>
  if (q.error) return <ErrorState error={q.error} onRetry={() => q.refetch()} />
  const { header: h, lines } = q.data
  const posted = h.status === 'posted'
  const debit = lines.reduce((n, l) => n + Number(l.debit), 0)
  const link = (to: string, label: string) => <Link className="underline-offset-4 hover:underline" to={`/journal-entries/${to}`}>{label}</Link>

  return (
    <div className="space-y-6">
      <RecordHeader title={h.number} meta={<StatusBadge status={h.status} />}
        actions={<>
          <PrintButton label={`Journal entry ${h.number}`} />
          {!posted && can('journal.post') && <Button disabled={post.isPending} onClick={() => post.mutate()}>Post</Button>}
          {posted && !h.reversed_by_id && !h.reverses_id && can('journal.write') && <Button variant="outline" disabled={reverse.isPending} onClick={() => reverse.mutate()}>Reverse</Button>}
        </>}
        facts={[
          { label: 'Date', value: formatDate(h.entry_date) },
          { label: 'Currency', value: h.currency },
          { label: 'Amount', value: formatAmount(h.total) },
          { label: 'Created', value: formatDateTime(h.created_at) },
          ...(h.posted_at ? [{ label: 'Posted', value: formatDateTime(h.posted_at) }] : []),
          ...(h.reverses_id ? [{ label: 'Reverses', value: link(h.reverses_id, 'original entry') }] : []),
          ...(h.reversed_by_id ? [{ label: 'Reversed by', value: link(h.reversed_by_id, 'reversing entry') }] : []),
        ]} />
      {(post.error || reverse.error) && <p role="alert" className="text-sm text-destructive">{(post.error ?? reverse.error)?.message}</p>}
      {h.memo && <p className="rounded-card bg-muted px-5 py-3 text-sm"><span className="text-muted-foreground">Memo </span>{h.memo}</p>}
      <Section title="Lines" description={`${lines.length} lines, ${debit.toFixed(2)} ${h.currency} each side`}>
        <DataGrid caption="Journal lines" columns={COLUMNS} rows={lines} getRowId={(l) => String(l.line_no)} columnPicker={false} />
      </Section>
      <PrintSheet docType="journal_entry" title="Journal entry" number={h.number} date={h.entry_date}
        facts={[['Currency', h.currency], ['Status', h.status], ['Posted', h.posted_at ? formatDateTime(h.posted_at) : null]]}
        columns={[{ header: '#' }, { header: 'Account' }, { header: 'Description' }, { header: 'Debit', align: 'right' }, { header: 'Credit', align: 'right' }]}
        rows={lines.map((l) => [l.line_no, `${l.account_code} ${l.account_name}`, l.description, Number(l.debit) > 0 ? l.debit : '', Number(l.credit) > 0 ? l.credit : ''])}
        totals={[[`Total ${h.currency}`, debit.toFixed(2)]]}
        notes={h.memo} signatures={signatures} />
    </div>
  )
}
