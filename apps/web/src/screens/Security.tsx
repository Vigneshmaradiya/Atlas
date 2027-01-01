import { stripSpaces } from '@/screens/auth/parts'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { toast } from 'sonner'
import { ok, done } from '@/api/call'
import { api } from '@/api/client'
import { authHeaders, forgetSession } from '@/auth-client'
import { PageHeader } from '@/components/page'
import { AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle } from '@/components/ui/alert-dialog'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'

/** Change your password, see where you are signed in, and sign out everywhere (native sign-in, ADR 0021). */
export default function Security({ embedded = false }: { embedded?: boolean }) {
  const qc = useQueryClient()
  const [current, setCurrent] = useState('')
  const [next, setNext] = useState('')
  const [confirm, setConfirm] = useState('')
  const [mismatch, setMismatch] = useState(false)
  const [asking, setAsking] = useState(false)
  const sessions = useQuery({ queryKey: ['sessions'], queryFn: () => ok(api.GET('/auth/sessions')) })
  const change = useMutation({
    mutationFn: () => done(api.POST('/auth/change-password', { body: { current_password: current, new_password: next }, headers: authHeaders })),
    onSuccess: () => { setCurrent(''); setNext(''); setConfirm(''); toast.success('Password changed. Your other devices were signed out.'); void qc.invalidateQueries({ queryKey: ['sessions'] }) },
  })
  const everywhere = useMutation({
    mutationFn: () => done(api.POST('/auth/logout-all', { headers: authHeaders })),
    onSuccess: () => { forgetSession(); window.location.assign('/') },
    onError: (e) => toast.error(e.message),
  })
  const mfa = useQuery({ queryKey: ['mfa'], queryFn: () => ok(api.GET('/auth/mfa')) })
  const [setup, setSetup] = useState<{ secret: string; otpauth_uri: string }>()
  const [mfaCode, setMfaCode] = useState('')
  const [recovery, setRecovery] = useState<string[]>()
  const enrol = useMutation({
    mutationFn: () => ok(api.POST('/auth/mfa/enrol', { headers: authHeaders })),
    onSuccess: (d) => { setSetup(d); setMfaCode(''); setRecovery(undefined) },
  })
  const confirmMfa = useMutation({
    mutationFn: () => ok(api.POST('/auth/mfa/confirm', { body: { code: mfaCode }, headers: authHeaders })),
    onSuccess: (d) => { setRecovery(d.recovery_codes); setSetup(undefined); setMfaCode(''); void qc.invalidateQueries({ queryKey: ['mfa'] }) },
  })
  const disableMfa = useMutation({
    mutationFn: () => done(api.POST('/auth/mfa/disable', { body: { code: mfaCode }, headers: authHeaders })),
    onSuccess: () => { setMfaCode(''); toast.success('Two-step verification is off.'); void qc.invalidateQueries({ queryKey: ['mfa'] }) },
  })
  const submit = (e: FormEvent) => {
    e.preventDefault()
    if (next !== confirm) { setMismatch(true); return }
    setMismatch(false)
    change.mutate()
  }
  return (
    <div className="max-w-2xl space-y-8">
      {!embedded && <PageHeader title="Password and sessions" description="Choose a new password, and see every place you are signed in." />}
      <form onSubmit={submit} className="space-y-4" aria-labelledby="pw-h">
        <h2 id="pw-h" className="text-lg font-semibold">Change password</h2>
        <div className="space-y-1.5"><Label htmlFor="pw-cur">Current password</Label><Input id="pw-cur" type="password" autoComplete="current-password" value={current} onKeyDown={(e) => { if (e.key === ' ') e.preventDefault() }} onChange={(e) => { stripSpaces(e); setCurrent(e.target.value) }} required /></div>
        <div className="space-y-1.5"><Label htmlFor="pw-new">New password</Label><Input id="pw-new" type="password" autoComplete="new-password" value={next} onKeyDown={(e) => { if (e.key === ' ') e.preventDefault() }} onChange={(e) => { stripSpaces(e); setNext(e.target.value) }} minLength={10} maxLength={128} required aria-describedby="pw-hint" /></div>
        <div className="space-y-1.5"><Label htmlFor="pw-conf">Confirm new password</Label><Input id="pw-conf" type="password" autoComplete="new-password" value={confirm} onKeyDown={(e) => { if (e.key === ' ') e.preventDefault() }} onChange={(e) => { stripSpaces(e); setConfirm(e.target.value) }} minLength={10} maxLength={128} required aria-describedby="pw-hint" /></div>
        <p id="pw-hint" className="text-sm text-muted-foreground">At least 10 characters. Do not use your email address or name. Your other devices are signed out when you change it.</p>
        {mismatch && <p role="alert" className="text-sm text-destructive">The two new passwords are not the same.</p>}
        {change.error && <p role="alert" className="text-sm text-destructive">{change.error.message}</p>}
        <Button type="submit" disabled={change.isPending}>Change password</Button>
      </form>

      <section className="space-y-3" aria-labelledby="mfa-h">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 id="mfa-h" className="text-lg font-semibold">Two-step verification</h2>
          {mfa.data && <Badge variant={mfa.data.enabled ? 'success' : 'secondary'}>{mfa.data.enabled ? 'On' : 'Off'}</Badge>}
        </div>
        {mfa.error && <p role="alert" className="text-sm text-destructive">{mfa.error.message}</p>}
        {recovery && (
          <div className="space-y-2 rounded-card border p-3">
            <p className="text-sm font-medium">Two-step verification is on. Save these recovery codes now: each works once, and they are not shown again. Your other devices were signed out.</p>
            <ul className="grid grid-cols-1 gap-1 font-mono text-sm sm:grid-cols-2" aria-label="Recovery codes">{recovery.map((c) => <li key={c} className="whitespace-nowrap">{c}</li>)}</ul>
            <Button variant="outline" onClick={() => setRecovery(undefined)}>I have saved them</Button>
          </div>
        )}
        {mfa.data && !mfa.data.enabled && !setup && !recovery && (
          <>
            <p className="text-sm text-muted-foreground">Ask for a 6-digit code from an authenticator app (such as Google Authenticator, Authy or 1Password) each time you sign in.</p>
            <Button onClick={() => enrol.mutate()} disabled={enrol.isPending}>Set up two-step verification</Button>
            {enrol.error && <p role="alert" className="text-sm text-destructive">{enrol.error.message}</p>}
          </>
        )}
        {setup && (
          <form className="space-y-3" onSubmit={(e) => { e.preventDefault(); confirmMfa.mutate() }}>
            <p className="text-sm">In your authenticator app add an account with this key (or <a className="underline" href={setup.otpauth_uri}>open the setup link</a> on your phone), then type the code it shows. Your other devices are signed out when you turn it on.</p>
            <p className="break-all font-mono text-sm" aria-label="Setup key">{setup.secret}</p>
            <div className="space-y-1.5"><Label htmlFor="mfa-code">Code from the app</Label><Input id="mfa-code" inputMode="numeric" autoComplete="one-time-code" maxLength={8} value={mfaCode} onChange={(e) => setMfaCode(e.target.value)} required /></div>
            {confirmMfa.error && <p role="alert" className="text-sm text-destructive">{confirmMfa.error.message}</p>}
            <div className="flex gap-2"><Button type="submit" disabled={confirmMfa.isPending}>Turn on</Button><Button type="button" variant="outline" onClick={() => setSetup(undefined)}>Cancel</Button></div>
          </form>
        )}
        {mfa.data?.enabled && !recovery && (
          <form className="space-y-3" onSubmit={(e) => { e.preventDefault(); disableMfa.mutate() }}>
            <p className="text-sm text-muted-foreground">{mfa.data.recovery_codes_left} recovery codes left. To turn it off, enter a current code or a recovery code.</p>
            <div className="space-y-1.5"><Label htmlFor="mfa-off">Code</Label><Input id="mfa-off" autoComplete="one-time-code" maxLength={32} value={mfaCode} onChange={(e) => setMfaCode(e.target.value)} required /></div>
            {disableMfa.error && <p role="alert" className="text-sm text-destructive">{disableMfa.error.message}</p>}
            <Button type="submit" variant="outline" disabled={disableMfa.isPending}>Turn off</Button>
          </form>
        )}
      </section>

      <section className="space-y-3" aria-labelledby="ses-h">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 id="ses-h" className="text-lg font-semibold">Where you are signed in</h2>
          <Button variant="outline" onClick={() => setAsking(true)}>Sign out everywhere</Button>
        </div>
        {sessions.error && <p role="alert" className="text-sm text-destructive">{sessions.error.message}</p>}
        <ul className="divide-y rounded-card border">
          {sessions.data?.map((s) => (
            <li key={s.id} className="flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-sm">
              <span className="min-w-0">
                <span className="block truncate font-medium">{s.user_agent ?? 'Unknown device'}</span>
                <span className="block text-xs text-muted-foreground">Last used {new Date(s.last_used_at).toLocaleString()}{s.ip ? ` from ${s.ip}` : ''}</span>
              </span>
              {s.current && <Badge variant="success">This device</Badge>}
            </li>
          ))}
        </ul>
        <p className="text-sm text-muted-foreground">A session that was signed out can still use Atlas for up to 15 minutes, until its current access ends.</p>
      </section>

      <AlertDialog open={asking} onOpenChange={setAsking}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Sign out everywhere?</AlertDialogTitle>
            <AlertDialogDescription>Every device, including this one, will have to sign in again.</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction onClick={() => everywhere.mutate()}>Sign out everywhere</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
