import { useMutation, useQueryClient } from '@tanstack/react-query'
import { useMemo, useState } from 'react'
import { toast } from 'sonner'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { ConnectionBadge } from '@/components/partner'
import { usePartnerLinks, type PartnerLink } from '@/lib/partner'
import { EmptyState, PageHeader } from '@/components/page'
import { AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle } from '@/components/ui/alert-dialog'
import { Button } from '@/components/ui/button'
import { formatDate } from '@/lib/format'
import { useMe } from '@/shell/me'
import { GuidePanel } from '@/components/guide'
import { partners as guide } from '@/help/organisation'

/** Every company connected to this organisation (or invited): who they are to you, the state, and revoke. */
export default function Partners() {
  const qc = useQueryClient()
  const { can } = useMe()
  const canWrite = can('partner.write')
  const links = usePartnerLinks()
  const [ending, setEnding] = useState<PartnerLink | null>(null)
  const revoke = useMutation({
    mutationFn: (l: PartnerLink) => ok(api.POST('/partners/links/{id}/revoke', { params: { path: { id: l.id } } })),
    onSuccess: () => { toast.success('The connection was ended for both organisations'); setEnding(null); return qc.invalidateQueries({ queryKey: ['partner-links'] }) },
  })
  const columns = useMemo<GridColumn<PartnerLink>[]>(() => [
    { id: 'org', header: 'Organisation', value: (l) => l.counterparty_name ?? l.counterparty_email ?? '', render: (l) => <span className="font-medium">{l.counterparty_name ?? l.counterparty_email ?? 'Invited'}</span> },
    { id: 'is', header: 'They are your', value: (l) => l.local_kind },
    { id: 'record', header: 'Your record', value: (l) => l.party_name },
    { id: 'status', header: 'Status', value: (l) => l.status, render: (l) => <ConnectionBadge link={l} /> },
    { id: 'who', header: 'Started by', value: (l) => (l.direction === 'outgoing' ? 'You invited them' : 'They invited you') },
    { id: 'date', header: 'Date', value: (l) => l.accepted_at ?? l.created_at, render: (l) => formatDate(l.accepted_at ?? l.created_at) },
    ...(canWrite ? [{ id: 'actions', header: 'Actions', value: () => '', render: (l: PartnerLink) => (l.status === 'active' || l.status === 'invited')
      ? <Button size="sm" variant="outline" onClick={() => { revoke.reset(); setEnding(l) }}>{l.status === 'active' ? 'Revoke' : 'Withdraw'}</Button> : null } satisfies GridColumn<PartnerLink>] : []),
  // eslint-disable-next-line react-hooks/exhaustive-deps
  ], [canWrite])
  const name = ending?.counterparty_name ?? ending?.counterparty_email ?? 'this partner'
  return (
    <div className="space-y-6">
      <PageHeader title="Partners" description="Companies connected to yours on Atlas. Invite a supplier or customer from their record in Master data; once they accept, you can send them purchase orders and they can answer." />
      <GuidePanel topic={guide} />
      <DataGrid cards caption="Partners" columns={columns} rows={links.data} getRowId={(l) => l.id} loading={links.isFetching} error={links.error} onRetry={() => links.refetch()}
        empty={<EmptyState title="No partners yet" hint="Open a supplier or customer and choose Invite to Atlas." />} />
      <AlertDialog open={!!ending} onOpenChange={(o) => !o && setEnding(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{ending?.status === 'active' ? `End the connection with ${name}?` : 'Withdraw this invitation?'}</AlertDialogTitle>
            <AlertDialogDescription>
              {ending?.status === 'active'
                ? 'Neither organisation can send the other anything new, and the other side is told. Documents already exchanged stay where they are.'
                : 'The invitation link stops working.'}
            </AlertDialogDescription>
          </AlertDialogHeader>
          {revoke.error && <p role="alert" className="text-sm text-destructive">{revoke.error.message}</p>}
          <AlertDialogFooter>
            <AlertDialogCancel>Keep it</AlertDialogCancel>
            <AlertDialogAction onClick={(e) => { e.preventDefault(); if (ending) revoke.mutate(ending) }} disabled={revoke.isPending}>{ending?.status === 'active' ? 'Revoke connection' : 'Withdraw'}</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
