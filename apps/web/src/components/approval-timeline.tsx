import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { MessageStrip } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { formatDateTime } from '@/lib/format'
import { cn } from '@/lib/utils'

type DocType = 'purchase_order' | 'requisition' | 'supplier_invoice'

/**
 * A document's approval timeline under an active workflow (ADR 0019): each step, who decided it, when and the comment.
 * Shows nothing when no workflow governs the document. With `actions`, the caller can approve or reject with a comment
 * from here (used where the page has no approve button of its own).
 */
export function ApprovalTimeline({ docType, id, actions = false, onDecided }: { docType: DocType; id: string; actions?: boolean; onDecided?: () => unknown }) {
  const qc = useQueryClient()
  const [comment, setComment] = useState('')
  // Under the document's own key prefix, so every invalidation of the document refreshes its timeline too.
  const key = [docType.replace('_', '-'), id, 'workflow-timeline']
  const q = useQuery({ queryKey: key, queryFn: () => ok(api.GET('/workflows/{doc_type}/{id}/timeline', { params: { path: { doc_type: docType, id } } })) })
  const decide = useMutation({
    mutationFn: (decision: 'approve' | 'reject') => ok(api.POST('/workflows/{doc_type}/{id}/decide', { params: { path: { doc_type: docType, id } }, body: { decision, comment: comment.trim() || null } })),
    onSuccess: async () => { setComment(''); await qc.invalidateQueries({ queryKey: key }); await qc.invalidateQueries({ queryKey: ['approvals-inbox'] }); await onDecided?.() },
  })
  const t = q.data?.timeline
  if (!t) return null
  return (
    <section aria-label="Approval timeline" className="space-y-3 rounded-card border px-4 py-3 text-sm">
      <h2 className="font-semibold">Approval workflow <span className="font-normal text-muted-foreground">version {t.version}, {t.status.replace('_', ' ')}</span></h2>
      <ol className="space-y-2">
        {t.steps.map((s) => (
          <li key={s.step.step_no} data-state={s.state} className={cn('space-y-0.5', s.state === 'waiting' && 'text-muted-foreground')}>
            <p>
              <span className="font-medium">Step {s.step.step_no}{s.step.name ? `, ${s.step.name}` : ''}</span>{' '}
              <span className="text-muted-foreground">{s.step.approver_kind === 'user' ? s.step.user_name : `${s.step.mode === 'all' ? 'every ' : ''}${s.step.role_name ?? 'role'}`}</span>
              {' '}<span>{s.state === 'done' ? 'done' : s.state === 'current' ? 'waiting now' : 'waiting'}</span>
            </p>
            {s.decisions.map((d, i) => (
              <p key={i} className="pl-4 text-muted-foreground">
                {d.decision === 'approved' ? 'Approved' : 'Rejected'} by {d.decided_by_name ?? 'a user'}, {formatDateTime(d.decided_at)}{d.comment ? `: ${d.comment}` : ''}
              </p>
            ))}
          </li>
        ))}
      </ol>
      {actions && (t.status === 'not_started' || t.status === 'pending') ? (
        <div className="space-y-2">
          {t.reason && <p className="text-muted-foreground">{t.reason}</p>}
          {t.can_act && (
            <div className="flex flex-wrap items-center gap-2">
              <Input aria-label="Approval comment" placeholder="Comment (needed to reject)" maxLength={500} value={comment} className="w-72" onChange={(e) => setComment(e.target.value)} />
              <Button disabled={decide.isPending} onClick={() => decide.mutate('approve')}>Approve</Button>
              <Button variant="outline" disabled={decide.isPending || !comment.trim()} onClick={() => decide.mutate('reject')}>Reject</Button>
            </div>
          )}
          {decide.error && <MessageStrip tone="error">{decide.error.message}</MessageStrip>}
        </div>
      ) : null}
    </section>
  )
}
