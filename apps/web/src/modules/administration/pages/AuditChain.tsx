import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { EmptyState, ErrorState, PageHeader, TableSkeleton } from '@/components/page'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'

/**
 * The tamper-evident ledger (ADR 0028): the head of each hash chain and the last check. Read-only apart from "Verify now",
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

  // The document numbering audit (ADR 0029): every legal series must be 1..N with no gap and no duplicate.
  const numbering = useQuery({ queryKey: ['audit-numbering'], queryFn: () => ok(api.GET('/audit/numbering/status')) })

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
      <ul className="divide-y rounded-card bg-card shadow-soft ring-1 ring-border/70">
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
      <div className="space-y-2">
        <h2 className="text-base font-semibold">Document numbering</h2>
        <p className="text-sm text-muted-foreground">Invoices, credit notes, journal entries, receipts and payments are numbered 1..N per company and fiscal year. This checks that no number is missing or used twice. Also available as <code>atlas-api audit numbering</code>.</p>
        {numbering.error && <ErrorState error={numbering.error} onRetry={() => numbering.refetch()} />}
        {numbering.data && (
          <>
            <Badge variant={numbering.data.ok ? 'success' : 'destructive'}>{numbering.data.ok ? 'No gaps or duplicates' : 'Exceptions found'}</Badge>
            {numbering.data.series.length === 0 && <EmptyState title="No numbered documents yet" hint="A series starts with the first document posted into a fiscal year." />}
            <ul className="divide-y rounded-card bg-card shadow-soft ring-1 ring-border/70">
              {numbering.data.series.map((s) => (
                <li key={`${s.company_id}-${s.fiscal_year}-${s.doc_type}`} className="flex flex-wrap items-center gap-2 p-3 text-sm">
                  <span className="font-medium">{s.company_name} {s.fiscal_year} {s.doc_type.replace('_', ' ')}</span>
                  <span className="text-muted-foreground">{s.found} found of {s.issued} issued</span>
                  <Badge variant={s.ok ? 'success' : 'destructive'}>{s.ok ? 'OK' : 'Exception'}</Badge>
                  {s.missing.length > 0 && <span className="text-destructive">missing {s.missing.join(', ')}</span>}
                  {s.duplicates.length > 0 && <span className="text-destructive">used twice {s.duplicates.join(', ')}</span>}
                  {s.beyond_counter.length > 0 && <span className="text-destructive">above the counter {s.beyond_counter.join(', ')}</span>}
                </li>
              ))}
            </ul>
          </>
        )}
      </div>
    </div>
  )
}
