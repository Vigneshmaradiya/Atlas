import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Check, Copy } from 'lucide-react'
import { useState, type FormEvent } from 'react'
import { toast } from 'sonner'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import type { components } from '@/api/schema'
import { EmptyState, ErrorState, PageHeader, TableSkeleton } from '@/components/page'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { fieldClass, Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { formatDateTime } from '@/lib/format'

type Invitation = components['schemas']['Invitation']

/** Atlas sends no email: the link is shown once (only a hash is stored), so the administrator passes it on. */
function LinkDialog({ who, token, onClose }: { who: string; token: string; onClose: () => void }) {
  const [copied, setCopied] = useState(false)
  const link = `${window.location.origin}/accept-invite?token=${token}`
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Invitation link for {who}</DialogTitle>
          <DialogDescription>Send this link to them yourself: Atlas does not send email. It is shown once and expires in 7 days. Resend makes a new link.</DialogDescription>
        </DialogHeader>
        <div className="flex items-center gap-2">
          <code aria-label="Invitation link" className="flex-1 break-all rounded-md border bg-muted px-3 py-2 font-mono text-xs select-all">{link}</code>
          <Button variant="outline" onClick={() => void navigator.clipboard.writeText(link).then(() => setCopied(true))}>
            {copied ? <Check className="size-4" aria-hidden /> : <Copy className="size-4" aria-hidden />}{copied ? 'Copied' : 'Copy'}
          </Button>
        </div>
        <DialogFooter><Button onClick={onClose}>Done</Button></DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

export default function Invitations() {
  const qc = useQueryClient()
  const [email, setEmail] = useState('')
  const [roleId, setRoleId] = useState('')
  const [link, setLink] = useState<{ who: string; token: string }>()
  const list = useQuery({ queryKey: ['invitations'], queryFn: () => ok(api.GET('/invitations')) })
  const roles = useQuery({ queryKey: ['roles'], queryFn: () => ok(api.GET('/roles')) })
  const refresh = () => qc.invalidateQueries({ queryKey: ['invitations'] })
  const invite = useMutation({
    mutationFn: () => ok(api.POST('/invitations', { body: { email, role_id: roleId } })),
    onSuccess: (r) => { setLink({ who: r.invitation.email, token: r.token }); setEmail(''); void refresh() },
  })
  const resend = useMutation({
    mutationFn: (i: Invitation) => ok(api.POST('/invitations/{id}/resend', { params: { path: { id: i.id } } })),
    onSuccess: (r) => { setLink({ who: r.invitation.email, token: r.token }); void refresh() },
    onError: (e) => toast.error(e.message),
  })
  const revoke = useMutation({
    mutationFn: (i: Invitation) => ok(api.POST('/invitations/{id}/revoke', { params: { path: { id: i.id } } })),
    onSuccess: (_, i) => { toast.success(`Invitation for ${i.email} revoked`); void refresh() },
    onError: (e) => toast.error(e.message),
  })
  const submit = (e: FormEvent) => { e.preventDefault(); invite.mutate() }
  const tone = (s: string) => (s === 'pending' ? 'success' : s === 'accepted' ? 'neutral' : 'warning')
  return (
    <div className="space-y-6">
      <PageHeader title="Invitations" description="Invite someone by email with a role. They open the link, choose a name and get an account." />
      <form onSubmit={submit} className="flex max-w-3xl flex-wrap items-end gap-3 rounded-card bg-card p-5 shadow-soft ring-1 ring-border/70" aria-label="Invite someone">
        <div className="min-w-56 flex-1 space-y-1.5"><Label htmlFor="i-email">Email</Label><Input id="i-email" type="email" value={email} onChange={(e) => setEmail(e.target.value)} maxLength={254} required /></div>
        <div className="space-y-1.5">
          <Label htmlFor="i-role">Role</Label>
          <select id="i-role" value={roleId} onChange={(e) => setRoleId(e.target.value)} required className={fieldClass + " capitalize"}>
            <option value="">Choose a role</option>
            {roles.data?.map((r) => <option key={r.id} value={r.id}>{r.name}</option>)}
          </select>
        </div>
        <Button type="submit" disabled={invite.isPending}>Create invitation</Button>
        {invite.error && <p role="alert" className="w-full text-sm text-destructive">{invite.error.message}</p>}
      </form>
      {list.error && <ErrorState error={list.error} onRetry={() => list.refetch()} />}
      {list.isPending && <TableSkeleton rows={3} cols={4} />}
      {list.data?.length === 0 && <EmptyState title="No invitations yet" hint="Invite your first colleague above." />}
      {!!list.data?.length && (
        <ul className="divide-y rounded-xl border bg-card" aria-label="Invitations">
          {list.data.map((i) => (
            <li key={i.id} className="flex flex-wrap items-center gap-3 p-4">
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2"><span className="font-medium">{i.email}</span><Badge variant={tone(i.status)}>{i.status}</Badge></div>
                <p className="text-sm text-muted-foreground"><span className="capitalize">{i.role_name}</span>, {i.status === 'accepted' || i.status === 'revoked' ? `created ${formatDateTime(i.created_at)}` : `expires ${formatDateTime(i.expires_at)}`}</p>
              </div>
              {(i.status === 'pending' || i.status === 'expired') && (
                <>
                  <Button variant="outline" size="sm" aria-label={`Resend invitation to ${i.email}`} disabled={resend.isPending} onClick={() => resend.mutate(i)}>Resend</Button>
                  <Button variant="outline" size="sm" aria-label={`Revoke invitation to ${i.email}`} disabled={revoke.isPending} onClick={() => revoke.mutate(i)}>Revoke</Button>
                </>
              )}
            </li>
          ))}
        </ul>
      )}
      {link && <LinkDialog who={link.who} token={link.token} onClose={() => setLink(undefined)} />}
    </div>
  )
}
