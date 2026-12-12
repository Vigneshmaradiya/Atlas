import { useMutation, useQueryClient } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { toast } from 'sonner'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import Security from '@/screens/Security'
import { useMe, type Me } from '@/shell/me'

/** Your own profile (name, language), then your password and sessions. Reached from the user menu. */
export default function Account() {
  const { me } = useMe()
  return (
    <div className="max-w-2xl space-y-8">
      <PageHeader title="Your profile" description="Your name and language, your password, and every place you are signed in." />
      {me && <ProfileForm key={me.display_name} me={me} />}
      <Security embedded />
    </div>
  )
}

function ProfileForm({ me }: { me: Me }) {
  const qc = useQueryClient()
  const [name, setName] = useState(me.display_name ?? '')
  const [language, setLanguage] = useState(me.language)
  const save = useMutation({
    mutationFn: () => ok(api.PATCH('/me', { body: { display_name: name, language } })),
    onSuccess: () => { toast.success('Profile saved'); void qc.invalidateQueries({ queryKey: ['me'] }) },
  })
  const submit = (e: FormEvent) => { e.preventDefault(); save.mutate() }
  return (
      <form onSubmit={submit} className="space-y-4" aria-labelledby="prof-h">
        <h2 id="prof-h" className="text-lg font-semibold">Profile</h2>
        <div className="space-y-1.5"><Label htmlFor="prof-email">Email</Label><Input id="prof-email" value={me.email ?? ''} readOnly disabled /></div>
        <div className="space-y-1.5"><Label htmlFor="prof-name">Display name</Label><Input id="prof-name" value={name} onChange={(e) => setName(e.target.value)} maxLength={100} required /></div>
        <div className="space-y-1.5">
          <Label htmlFor="prof-lang">Language</Label>
          <select id="prof-lang" value={language} onChange={(e) => setLanguage(e.target.value)} className="h-9 w-full rounded-md border bg-background px-3 text-sm">
            <option value="en">English</option>
          </select>
          <p className="text-sm text-muted-foreground">English is the only language Atlas has today. Your choice is saved, so other languages apply to you when they arrive.</p>
        </div>
        {save.error && <p role="alert" className="text-sm text-destructive">{save.error.message}</p>}
        <Button type="submit" disabled={save.isPending}>Save profile</Button>
      </form>
  )
}
