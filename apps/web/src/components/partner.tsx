import { useMutation, useQueryClient } from '@tanstack/react-query'
import { Check, Copy } from 'lucide-react'
import { useState } from 'react'
import { Link } from 'react-router'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { Field, FormDialog } from '@/components/form'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { MessageStrip } from '@/components/page'
import { afterSignIn, pendingPartnerToken } from '@/lib/partner-token'
import type { Kind, PartnerLink } from '@/lib/partner'
import { useMe } from '@/shell/me'

const WORDS: Record<string, string> = { invited: 'Invited', declined: 'Declined', revoked: 'Not connected', expired: 'Invitation expired' }

/** "Not connected", "Invited" or "Connected with <organisation>". The words always show; colour is never the only signal. */
export function ConnectionBadge({ link }: { link?: PartnerLink }) {
  const text = !link ? 'Not connected' : link.status === 'active' ? `Connected with ${link.counterparty_name ?? 'a partner'}` : (WORDS[link.status] ?? link.status)
  const tone = link?.status === 'active' ? 'text-success' : link?.status === 'invited' ? 'text-info' : 'text-muted-foreground'
  return <span className={`whitespace-nowrap font-semibold ${tone}`}>{text}</span>
}

/** Shows an invitation link once, with a button to copy it. */
function LinkBox({ url }: { url: string }) {
  const [copied, setCopied] = useState(false)
  return (
    <div className="space-y-2">
      <p className="text-sm">The invitation was queued as an email, and you can also pass the link on yourself. It works once and expires in 14 days.</p>
      <Input readOnly value={url} aria-label="Invitation link" onFocus={(e) => e.currentTarget.select()} />
      <Button type="button" variant="outline" onClick={() => { void navigator.clipboard?.writeText(url); setCopied(true) }}>
        {copied ? <Check className="size-4" aria-hidden /> : <Copy className="size-4" aria-hidden />} Copy invitation link
      </Button>
    </div>
  )
}

/**
 * "Invite to Atlas": asks for the contact email of a supplier or customer record and creates the invitation. Inviting someone
 * who is already invited makes a fresh link.
 */
export function InviteDialog({ kind, party, open, onOpenChange }: { kind: Kind; party: { id: string; name: string; email?: string | null }; open: boolean; onOpenChange: (o: boolean) => void }) {
  const qc = useQueryClient()
  const [email, setEmail] = useState(party.email ?? '')
  const invite = useMutation({
    mutationFn: () => ok(api.POST('/partners/invitations', { body: { kind, party_id: party.id, email } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: ['partner-links'] }),
  })
  const who = kind === 'supplier' ? 'supplier' : 'customer'
  return (
    <FormDialog title={`Invite ${party.name} to Atlas`} open={open} onOpenChange={(o) => { if (!o) invite.reset(); onOpenChange(o) }}
      description={`${party.name} gets an invitation to connect its own Atlas organisation to yours as your ${who}. Nothing is shared until they accept, and afterwards they see only what you send them.`}
      onSubmit={() => (invite.data ? onOpenChange(false) : invite.mutate())} pending={invite.isPending} error={invite.error} submitLabel={invite.data ? 'Done' : 'Create invitation'}>
      {invite.data ? <LinkBox url={invite.data.url} /> : (
        <Field label="Contact email" htmlFor="invite-email" hint={`Where to send the invitation for ${party.name}.`}>
          <Input id="invite-email" type="email" required maxLength={254} value={email} onChange={(e) => setEmail(e.target.value)} />
        </Field>
      )}
    </FormDialog>
  )
}

/** The grid cell and button pair used by the Suppliers and Customers lists and the supplier page. */
export function InviteButton({ kind, party, link }: { kind: Kind; party: { id: string; name: string; email?: string | null }; link?: PartnerLink }) {
  const { can } = useMe()
  const [open, setOpen] = useState(false)
  if (!can('partner.write') || link?.status === 'active') return null
  return (
    <>
      <Button size="sm" variant="outline" onClick={() => setOpen(true)}>{link?.status === 'invited' ? 'New invitation link' : 'Invite to Atlas'}</Button>
      {open && <InviteDialog kind={kind} party={party} open={open} onOpenChange={setOpen} />}
    </>
  )
}

/** On Home, when a partner invitation was opened before signing in or signing up and has not been accepted yet. */
export function PendingInvitation() {
  if (!pendingPartnerToken()) return null
  return (
    <MessageStrip tone="info" title="A partner invitation is waiting" className="mb-4">
      You opened an invitation to connect on Atlas. <Link className="underline" to={afterSignIn()}>Review it and accept as your organisation</Link>.
    </MessageStrip>
  )
}
