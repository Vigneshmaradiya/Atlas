import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { toast } from 'sonner'
import { done, ok } from '@/api/call'
import { api } from '@/api/client'
import type { components } from '@/api/schema'
import { ErrorState, MessageStrip, PageHeader, Section, TableSkeleton } from '@/components/page'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { GuidePanel } from '@/components/guide'
import { organisation as guide } from '@/help/organisation'
import { OptionSelect } from '@/components/controls'
import { signOut } from '@/auth-client'

type View = components['schemas']['OrganisationView']
type Domain = components['schemas']['DomainView']

/** Administration > Organisation (ADR 0022): name, address, custom domains with their DNS proof, and how people may join. */
export default function Organisation() {
  const qc = useQueryClient()
  const q = useQuery({ queryKey: ['organisation'], queryFn: () => ok(api.GET('/organisation')) })
  const roles = useQuery({ queryKey: ['roles'], queryFn: () => ok(api.GET('/roles')) })
  const refresh = () => qc.invalidateQueries({ queryKey: ['organisation'] })
  if (q.error) return <ErrorState error={q.error} onRetry={() => q.refetch()} />
  if (!q.data) return <TableSkeleton rows={4} cols={2} />
  return (
    <div className="space-y-8">
      <PageHeader title="Organisation" description="Your organisation's name, address and how people join it." />
      <GuidePanel topic={guide} />
      <Details key={q.data.slug ?? 'none'} v={q.data} onSaved={refresh} />
      <Domains v={q.data} onChanged={refresh} />
      <Joining v={q.data} roles={roles.data ?? []} onSaved={refresh} />
      <DangerZone name={q.data.name} />
    </div>
  )
}

const patch = (body: components['schemas']['SettingsPatch']) => ok(api.PATCH('/organisation', { body }))

function Details({ v, onSaved }: { v: View; onSaved: () => void }) {
  const [name, setName] = useState(v.name)
  const [slug, setSlug] = useState(v.slug ?? '')
  const save = useMutation({
    mutationFn: () => patch({ name, slug: slug || undefined }),
    onSuccess: () => { toast.success('Organisation saved'); onSaved() },
  })
  const moving = !!v.slug && slug !== v.slug
  const submit = (e: FormEvent) => { e.preventDefault(); save.mutate() }
  return (
    <Section title="Name and address">
      <form onSubmit={submit} className="max-w-xl space-y-4" aria-label="Name and address">
        <div className="space-y-1.5"><Label htmlFor="o-name">Organisation name</Label><Input id="o-name" value={name} onChange={(e) => setName(e.target.value)} maxLength={200} required /></div>
        <div className="space-y-1.5">
          <Label htmlFor="o-slug">Address</Label>
          <Input id="o-slug" value={slug} onChange={(e) => setSlug(e.target.value.toLowerCase())} minLength={3} maxLength={40} spellCheck={false} aria-describedby="o-slug-help" />
          <p id="o-slug-help" className="text-sm text-muted-foreground">
            {v.base_domain ? <>People reach you at <strong>{slug || 'your-address'}.{v.base_domain}</strong>.</> : 'No base domain is configured on this installation, so there is no subdomain address.'}
          </p>
        </div>
        {moving && <MessageStrip tone="warning" title="Changing the address">The old address stops working at once and nothing redirects from it. Tell your people the new one.</MessageStrip>}
        {save.error && <p role="alert" className="text-sm text-destructive">{save.error.message}</p>}
        <Button type="submit" disabled={save.isPending}>Save</Button>
      </form>
    </Section>
  )
}

function Domains({ v, onChanged }: { v: View; onChanged: () => void }) {
  const [domain, setDomain] = useState('')
  const add = useMutation({
    mutationFn: () => ok(api.POST('/organisation/domains', { body: { domain } })),
    onSuccess: () => { setDomain(''); onChanged() },
  })
  const verify = useMutation({
    mutationFn: (d: Domain) => ok(api.POST('/organisation/domains/{id}/verify', { params: { path: { id: d.id } } })),
    onSuccess: (d) => { toast.success(`${d.domain} is verified`); onChanged() },
    onError: (e) => toast.error(e.message),
  })
  const remove = useMutation({
    mutationFn: (d: Domain) => api.DELETE('/organisation/domains/{id}', { params: { path: { id: d.id } } }),
    onSuccess: onChanged,
  })
  return (
    <Section title="Your own domain" description="Optional. Use an address of your own, such as erp.acme.com, by proving you control it.">
      <ul className="max-w-3xl divide-y rounded-card bg-card shadow-soft ring-1 ring-border/70" aria-label="Custom domains">
        {v.domains.length === 0 && <li className="p-4 text-sm text-muted-foreground">No custom domains yet.</li>}
        {v.domains.map((d) => (
          <li key={d.id} className="space-y-2 p-4">
            <div className="flex flex-wrap items-center gap-2">
              <span className="font-medium">{d.domain}</span>
              <Badge variant={d.verified ? 'success' : 'warning'}>{d.verified ? 'Verified' : 'Not verified'}</Badge>
              <span className="flex-1" />
              {!d.verified && <Button size="sm" variant="outline" aria-label={`Verify ${d.domain}`} disabled={verify.isPending} onClick={() => verify.mutate(d)}>Verify</Button>}
              <Button size="sm" variant="outline" aria-label={`Remove ${d.domain}`} onClick={() => remove.mutate(d)}>Remove</Button>
            </div>
            {!d.verified && (
              <div className="text-sm text-muted-foreground">
                <p>At your DNS provider add a TXT record, then press Verify (DNS can take a while to spread):</p>
                <p>Name <code className="select-all rounded bg-muted px-1 font-mono">{d.record_name}</code></p>
                <p>Value <code className="select-all break-all rounded bg-muted px-1 font-mono">{d.record_value}</code></p>
                <p>Also point <code className="font-mono">{d.domain}</code> at this server (a CNAME or A record).</p>
              </div>
            )}
          </li>
        ))}
      </ul>
      <form onSubmit={(e) => { e.preventDefault(); add.mutate() }} className="mt-3 flex max-w-3xl flex-wrap items-end gap-3" aria-label="Add a domain">
        <div className="min-w-56 flex-1 space-y-1.5"><Label htmlFor="d-name">Domain</Label><Input id="d-name" value={domain} onChange={(e) => setDomain(e.target.value)} placeholder="erp.acme.com" required /></div>
        <Button type="submit" disabled={add.isPending}>Add domain</Button>
        {add.error && <p role="alert" className="w-full text-sm text-destructive">{add.error.message}</p>}
      </form>
    </Section>
  )
}

/** Deleting the organisation (ADR 0046): soft delete, so the person must type its exact name first. Signs out on success. */
function DangerZone({ name }: { name: string }) {
  const [confirm, setConfirm] = useState('')
  const del = useMutation({
    mutationFn: () => done(api.DELETE('/organisation', { body: { confirm } })),
    onSuccess: () => { void signOut() },
  })
  return (
    <Section title="Delete this organisation" description="Nobody will be able to sign in, and connections with partner organisations end. Your ledgers and audit log are kept, and an operator can restore the organisation.">
      <form onSubmit={(e) => { e.preventDefault(); del.mutate() }} className="max-w-xl space-y-3" aria-label="Delete organisation">
        <div className="space-y-1.5">
          <Label htmlFor="o-del">Type <strong>{name}</strong> to confirm</Label>
          <Input id="o-del" value={confirm} onChange={(e) => setConfirm(e.target.value)} autoComplete="off" spellCheck={false} />
        </div>
        {del.error && <p role="alert" className="text-sm text-destructive">{del.error.message}</p>}
        <Button type="submit" variant="destructive" disabled={del.isPending || confirm.trim() !== name}>Delete organisation</Button>
      </form>
    </Section>
  )
}

function Joining({ v, roles, onSaved }: { v: View; roles: components['schemas']['RoleRow'][]; onSaved: () => void }) {
  const [policy, setPolicy] = useState(v.join_policy)
  const [domains, setDomains] = useState(v.allowed_email_domains.join(', '))
  const [role, setRole] = useState(v.join_role_id ?? '')
  const save = useMutation({
    mutationFn: () => patch({ join_policy: policy, allowed_email_domains: domains.split(/[,\s]+/).filter(Boolean), join_role_id: role || undefined }),
    onSuccess: () => { toast.success('Joining rules saved'); onSaved() },
  })
  // Roles that can manage people are not offered as the default for people who join.
  const offered = roles.filter((r) => !r.permissions.includes('user.write') && !r.permissions.includes('organisation.manage'))
  return (
    <Section title="Joining by email domain" description="Let colleagues ask to join from your organisation's address, using their work email.">
      <form onSubmit={(e) => { e.preventDefault(); save.mutate() }} className="max-w-xl space-y-4" aria-label="Joining rules">
        <div className="space-y-1.5">
          <Label htmlFor="j-policy">Who may join</Label>
          <OptionSelect label="Who may join" className="w-full" value={policy} onChange={setPolicy} options={[{ value: 'none', label: 'Nobody: people are invited' }, { value: 'request', label: 'People ask, an administrator approves' }, { value: 'auto', label: 'People join by themselves', disabled: !v.auto_join_available }]} />
          {!v.auto_join_available && <p className="text-sm text-muted-foreground">Joining by themselves needs email verification, and this installation cannot send email yet.</p>}
        </div>
        {policy !== 'none' && <>
          <div className="space-y-1.5"><Label htmlFor="j-domains">Email domains</Label><Input id="j-domains" value={domains} onChange={(e) => setDomains(e.target.value)} placeholder="acme.com, acme.co.uk" /></div>
          <div className="space-y-1.5">
            <Label htmlFor="j-role">Role for people who join</Label>
            <OptionSelect label="Role" className="w-full capitalize" value={role} onChange={setRole} options={[{ value: '', label: 'Choose a role' }, ...offered.map((r) => ({ value: r.id, label: r.name }))]} />
          </div>
        </>}
        {save.error && <p role="alert" className="text-sm text-destructive">{save.error.message}</p>}
        <Button type="submit" disabled={save.isPending}>Save joining rules</Button>
      </form>
    </Section>
  )
}
