import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { EmptyState, ErrorState, PageHeader, TableSkeleton } from '@/components/page'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'

/**
 * The tamper-evident ledger (ADR 0055): the head of each hash chain and the last check. Read-only apart from "Verify now",
 * which recomputes every hash (read only) and records the result. The head is what to keep outside the database.
 */
export default function AuditChain() {
  const qc = useQueryClient()
  const status = useQuery({ queryKey: ['audit-chain'], queryFn: () => ok(api.GET('/audit/chain/status')) })
  const verify = useMutation({
    mutationFn: () => ok(api.POST('/audit/chain/verify')),
    onSuccess: (rows) => {
      qc.setQueryData(['audit-chain'], rows)
      const bad = rows.filter((r) => r.last_verified && !r.last_verified.ok).length
      if (bad > 0) toast.error(`${bad} chain(s) do not verify`)
      else toast.success('Every chain verifies')
    },
    onError: (e) => toast.error(e.message),
  })

  return (
    <div className="space-y-6">
      <PageHeader
        title="Ledger integrity"
        description="Posted journal entries and the audit log are chained with SHA-256 hashes, so a later change to any of them shows up. Keep the head hashes somewhere outside this database: see the audit chain guide."
        actions={<Button onClick={() => verify.mutate()} disabled={verify.isPending}>{verify.isPending ? 'Verifying…' : 'Verify now'}</Button>}
      />
      {status.error && <ErrorState error={status.error} onRetry={() => status.refetch()} />}
      {status.isPending && <TableSkeleton rows={3} cols={4} />}
      {status.data?.length === 0 && <EmptyState title="Nothing chained yet" hint="A chain starts with the first posting or audit entry after this feature was installed." />}
      <ul className="divide-y rounded-xl border bg-card">
        {status.data?.map((c) => (
          <li key={c.chain} className="space-y-1 p-4">
            <div className="flex flex-wrap items-center gap-2">
              <span className="font-medium">{c.chain === 'audit' ? 'Audit log' : `Journal ${c.chain.slice('journal:'.length, 'journal:'.length + 8)}…`}</span>
              <span className="text-sm text-muted-foreground">{c.last_seq} entries covered</span>
              {c.last_verified
                ? <Badge variant={c.last_verified.ok ? 'success' : 'destructive'}>{c.last_verified.ok ? 'Verified' : 'Break found'} {c.last_verified.verified_at}</Badge>
                : <Badge variant="neutral">Not verified yet</Badge>}
            </div>
            <p className="break-all font-mono text-xs text-muted-foreground">head {c.last_hash} · updated {c.updated_at}</p>
            {c.last_verified && !c.last_verified.ok && <p className="text-sm text-destructive">{JSON.stringify(c.last_verified.detail)}</p>}
          </li>
        ))}
      </ul>
    </div>
  )
}
