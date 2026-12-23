import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { Link } from 'react-router'
import { toast } from 'sonner'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import type { components } from '@/api/schema'
import { OptionSelect } from '@/components/controls'
import { Field } from '@/components/form'
import { WorkerWarning } from '@/components/email-document'
import { GuidePanel } from '@/components/guide'
import { ErrorState, MessageStrip, PageHeader, TableSkeleton } from '@/components/page'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { email as guide } from '@/help/integrations'

type Settings = components['schemas']['EmailSettings']
type Form = components['schemas']['EmailSettingsInput']

const toForm = (s: Settings): Form => ({
  enabled: s.enabled, host: s.host, port: s.port, security: s.security, username: s.username ?? '', password: '',
  from_name: s.from_name ?? '', from_address: s.from_address, reply_to: s.reply_to ?? '', user_hourly_limit: s.user_hourly_limit,
})
const PORT: Record<string, number> = { starttls: 587, tls: 465, none: 25 }

function SettingsForm({ settings }: { settings: Settings }) {
  const qc = useQueryClient()
  const [form, setForm] = useState<Form>(() => toForm(settings))
  const [to, setTo] = useState('')
  const set = <K extends keyof Form>(k: K, v: Form[K]) => setForm((f) => ({ ...f, [k]: v }))
  const save = useMutation({
    mutationFn: () => ok(api.PUT('/email/settings', { body: form })),
    onSuccess: (s) => { qc.setQueryData(['email-settings'], s); setForm(toForm(s)); toast.success(s.enabled ? 'E-mail settings saved' : 'E-mail is off') },
  })
  const test = useMutation({ mutationFn: () => ok(api.POST('/email/test', { body: { to: to.trim() } })) })
  return (
    <div className="max-w-2xl space-y-8">
      <form className="space-y-5" onSubmit={(e) => { e.preventDefault(); save.mutate() }}>
        <label className="flex items-center gap-3 text-sm font-medium">
          <input id="em-enabled" type="checkbox" role="switch" className="size-4" checked={form.enabled} onChange={(e) => set('enabled', e.target.checked)} />
          Allow people to e-mail documents
          <Badge variant={settings.enabled ? 'success' : 'neutral'}>{settings.enabled ? 'On' : 'Off'}</Badge>
        </label>
        <div className="grid gap-5 sm:grid-cols-[1fr_9rem]">
          <Field label="Server" htmlFor="em-host" hint="For example smtp.gmail.com or smtp.office365.com."><Input id="em-host" value={form.host} onChange={(e) => set('host', e.target.value)} autoComplete="off" /></Field>
          <Field label="Port" htmlFor="em-port"><Input id="em-port" type="number" min={1} max={65535} value={form.port} onChange={(e) => set('port', Number(e.target.value))} /></Field>
        </div>
        <Field label="Security" htmlFor="em-sec" hint="STARTTLS (port 587) or TLS (port 465). No security is only accepted for a server on this machine (localhost).">
          <OptionSelect id="em-sec" label="Security" className="w-full" value={form.security} onChange={(v) => setForm((f) => ({ ...f, security: v, port: PORT[v] ?? f.port }))}
            options={[{ value: 'starttls', label: 'STARTTLS' }, { value: 'tls', label: 'TLS' }, { value: 'none', label: 'None (localhost only)' }]} />
        </Field>
        <div className="grid gap-5 sm:grid-cols-2">
          <Field label="User name" htmlFor="em-user" hint="Leave empty for a server without sign-in."><Input id="em-user" value={form.username ?? ''} onChange={(e) => set('username', e.target.value)} autoComplete="off" /></Field>
          <Field label="Password" htmlFor="em-pw" hint={`${settings.password_set ? 'A password is saved. Leave empty to keep it; it is never shown again. ' : ''}${settings.secrets_key_configured ? 'It is encrypted before it is saved. Use a dedicated app password or a limited account.' : 'This server has no ATLAS_SECRETS_KEY, so a password cannot be stored here: ask whoever runs Atlas to set it (the worker needs it too), or leave this empty if your mail server needs none.'}`}>
            <Input id="em-pw" type="password" value={form.password ?? ''} onChange={(e) => set('password', e.target.value)} autoComplete="new-password" placeholder={settings.password_set ? '••••••••' : ''} />
          </Field>
        </div>
        <div className="grid gap-5 sm:grid-cols-2">
          <Field label="From name" htmlFor="em-fn"><Input id="em-fn" value={form.from_name ?? ''} onChange={(e) => set('from_name', e.target.value)} /></Field>
          <Field label="From address" htmlFor="em-fa" hint="Usually the same account as the user name."><Input id="em-fa" type="email" value={form.from_address} onChange={(e) => set('from_address', e.target.value)} /></Field>
        </div>
        <Field label="Reply-to address" htmlFor="em-rt" hint="Optional. Replies go here instead of the from address."><Input id="em-rt" type="email" value={form.reply_to ?? ''} onChange={(e) => set('reply_to', e.target.value)} /></Field>
        <Field label="E-mails per person per hour" htmlFor="em-lim"><Input id="em-lim" type="number" min={1} max={1000} value={form.user_hourly_limit} onChange={(e) => set('user_hourly_limit', Number(e.target.value))} /></Field>
        {save.error && <MessageStrip tone="error">{save.error.message}</MessageStrip>}
        <Button type="submit" disabled={save.isPending}>Save</Button>
      </form>
      <section className="space-y-3 border-t pt-6" aria-labelledby="em-test-h">
        <h2 id="em-test-h" className="text-lg font-medium">Send test e-mail</h2>
        <p className="text-sm text-muted-foreground">Uses the saved settings (save first) and shows exactly what the mail server answered.</p>
        <div className="flex flex-wrap items-end gap-3">
          <Field label="Send the test to" htmlFor="em-test-to" className="min-w-64 flex-1"><Input id="em-test-to" type="email" value={to} onChange={(e) => setTo(e.target.value)} placeholder="you@example.com" /></Field>
          <Button type="button" variant="outline" disabled={!to.trim() || test.isPending} onClick={() => test.mutate()}>Send test e-mail</Button>
        </div>
        {test.data?.ok && <MessageStrip tone="success">The mail server accepted the test e-mail. Check the inbox of {to}.</MessageStrip>}
        {test.data && !test.data.ok && <MessageStrip tone="error" title="The mail server did not accept it">{test.data.error}</MessageStrip>}
        {test.error && <MessageStrip tone="error">{test.error.message}</MessageStrip>}
      </section>
    </div>
  )
}

export default function EmailSettings() {
  const q = useQuery({ queryKey: ['email-settings'], queryFn: () => ok(api.GET('/email/settings')) })
  return (
    <div className="space-y-6">
      <PageHeader title="E-mail" description="The mail account Atlas uses to e-mail documents. Mail is sent from your own account." actions={<Button variant="outline" render={<Link to="/email-log" />}>Sent e-mails</Button>} />
      <WorkerWarning />
      <GuidePanel topic={guide} />
      {q.error && <ErrorState error={q.error} onRetry={() => q.refetch()} />}
      {q.isPending && <TableSkeleton rows={4} cols={2} />}
      {q.data && <SettingsForm settings={q.data} />}
    </div>
  )
}
