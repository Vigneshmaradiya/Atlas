import { useMutation, useQuery } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { useSearchParams } from 'react-router'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'

/** Public page behind an invitation link: confirm who it is for, choose a name, get a one-time password. */
export default function AcceptInvite() {
  const token = useSearchParams()[0].get('token') ?? ''
  const [name, setName] = useState('')
  const preview = useQuery({ queryKey: ['invitation', token], enabled: !!token, retry: false, queryFn: () => ok(api.GET('/invitations/lookup', { params: { query: { token } } })) })
  const accept = useMutation({ mutationFn: () => ok(api.POST('/invitations/accept', { body: { token, display_name: name } })) })
  const submit = (e: FormEvent) => { e.preventDefault(); accept.mutate() }
  return (
    <main className="mx-auto max-w-md space-y-5 p-8">
      <h1 className="font-display text-3xl">Join your team on Atlas</h1>
      {(!token || preview.error) && <p role="alert" className="text-destructive">This invitation link is not valid. It may have expired, been revoked or already been used. Ask your administrator for a new one.</p>}
      {preview.data && !accept.data && (
        <form onSubmit={submit} className="space-y-4">
          <p className="text-sm text-muted-foreground">{preview.data.organisation} invited <strong>{preview.data.email}</strong>.</p>
          <div className="space-y-1.5"><Label htmlFor="a-name">Your full name</Label><Input id="a-name" value={name} onChange={(e) => setName(e.target.value)} maxLength={100} required /></div>
          {accept.error && <p role="alert" className="text-sm text-destructive">{accept.error.message}</p>}
          <Button type="submit" disabled={accept.isPending}>Create my account</Button>
        </form>
      )}
      {accept.data && (
        <div className="space-y-3">
          <p>Your account <strong>{accept.data.email}</strong> is ready. Sign in with this temporary password; you choose your own at first sign-in. It is shown once.</p>
          <code aria-label="Temporary password" className="block rounded-md border bg-muted px-3 py-2 font-mono text-sm select-all">{accept.data.temporary_password}</code>
          <Button render={<a href="/" />}>Go to sign in</Button>
        </div>
      )}
    </main>
  )
}
