import { useMutation, useQueryClient } from '@tanstack/react-query'
import { useEffect, useRef, useState, type FormEvent, type PointerEvent } from 'react'
import { toast } from 'sonner'
import { ApiFailure, ok } from '@/api/call'
import { api } from '@/api/client'
import { authedFetch } from '@/lib/branding'
import { PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import Security from '@/screens/Security'
import { useMe, type Me } from '@/shell/me'
import { OptionSelect } from '@/components/controls'

/** Your own profile (name, language), then your password and sessions. Reached from the user menu. */
export default function Account() {
  const { me } = useMe()
  return (
    <div className="max-w-2xl space-y-8">
      <PageHeader title="Your profile" description="Your name and language, your signature, your password, and every place you are signed in." />
      {me && <ProfileForm key={me.display_name} me={me} />}
      {me && <SignatureCard hasSignature={me.has_signature} />}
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
          <OptionSelect label="Language" className="w-full" value={language} onChange={setLanguage} options={[{ value: 'en', label: 'English' }]} />
          <p className="text-sm text-muted-foreground">English is the only language Atlas has today. Your choice is saved, so other languages apply to you when they arrive.</p>
        </div>
        {save.error && <p role="alert" className="text-sm text-destructive">{save.error.message}</p>}
        <Button type="submit" disabled={save.isPending}>Save profile</Button>
      </form>
  )
}

const MAX_SIGNATURE = 200 * 1024

/** The signature printed under "Prepared by" or "Authorised by" on documents you prepared or approved: drawn here or uploaded. */
function SignatureCard({ hasSignature }: { hasSignature: boolean }) {
  const qc = useQueryClient()
  const canvas = useRef<HTMLCanvasElement>(null)
  const last = useRef<{ x: number; y: number } | null>(null)
  const [inked, setInked] = useState(false)
  const [url, setUrl] = useState<string>()
  const [version, setVersion] = useState(0)
  useEffect(() => {
    if (!hasSignature) return
    let obj: string | undefined
    let live = true
    void authedFetch('/me/signature').then(async (r) => {
      if (!r.ok || !live) return
      obj = URL.createObjectURL(await r.blob())
      setUrl(obj)
    })
    return () => { live = false; if (obj) URL.revokeObjectURL(obj) }
  }, [hasSignature, version])
  const refresh = () => { setVersion((v) => v + 1); void qc.invalidateQueries({ queryKey: ['me'] }) }
  const upload = useMutation({
    mutationFn: async (file: Blob) => {
      if (file.size > MAX_SIGNATURE) throw new Error('The signature must be at most 200 KB.')
      const r = await authedFetch('/me/signature', { method: 'PUT', body: file, headers: { 'Content-Type': 'application/octet-stream' } })
      if (!r.ok) throw new ApiFailure(r.status, (await r.json().catch(() => undefined))?.error?.message)
    },
    onSuccess: () => { toast.success('Signature saved'); clear(); refresh() },
  })
  const remove = useMutation({
    mutationFn: async () => { const r = await authedFetch('/me/signature', { method: 'DELETE' }); if (!r.ok) throw new ApiFailure(r.status) },
    onSuccess: () => { toast.success('Signature removed'); refresh() },
  })
  const pos = (e: PointerEvent<HTMLCanvasElement>) => {
    const r = e.currentTarget.getBoundingClientRect()
    return { x: ((e.clientX - r.left) * e.currentTarget.width) / r.width, y: ((e.clientY - r.top) * e.currentTarget.height) / r.height }
  }
  const draw = (e: PointerEvent<HTMLCanvasElement>) => {
    if (!last.current) return
    const ctx = e.currentTarget.getContext('2d')!
    const p = pos(e)
    ctx.lineWidth = 3; ctx.lineCap = 'round'; ctx.strokeStyle = '#111'
    ctx.beginPath(); ctx.moveTo(last.current.x, last.current.y); ctx.lineTo(p.x, p.y); ctx.stroke()
    last.current = p
    setInked(true)
  }
  const clear = () => { const c = canvas.current; c?.getContext('2d')?.clearRect(0, 0, c.width, c.height); setInked(false) }
  const saveDrawn = () => canvas.current?.toBlob((b) => { if (b) upload.mutate(b) }, 'image/png')
  const error = upload.error ?? remove.error
  return (
    <section className="space-y-4" aria-labelledby="sig-h">
      <h2 id="sig-h" className="text-lg font-semibold">Signature</h2>
      <p className="text-sm text-muted-foreground">
        An optional picture of your signature, printed on documents you prepared or approved, with your name and the date. It is not a legally
        qualified electronic signature. Only people who can open such a document see it there; it is never listed for others. PNG or JPEG, up to 200 KB.
      </p>
      <div className="flex flex-wrap items-center gap-4">
        <div className="grid h-24 w-48 place-items-center rounded-lg border bg-white">
          {hasSignature && url ? <img src={url} alt="Your current signature" className="max-h-20 max-w-44 object-contain" /> : <span className="text-xs text-muted-foreground">No signature</span>}
        </div>
        {hasSignature && <Button type="button" variant="outline" disabled={remove.isPending} onClick={() => remove.mutate()}>Remove signature</Button>}
      </div>
      <div className="space-y-2">
        <Label htmlFor="sig-pad">Draw your signature</Label>
        <canvas id="sig-pad" ref={canvas} width={480} height={160} aria-label="Signature drawing pad" data-testid="signature-pad"
          className="h-40 w-full max-w-lg touch-none rounded-lg border bg-white"
          onPointerDown={(e) => { e.currentTarget.setPointerCapture(e.pointerId); last.current = pos(e) }}
          onPointerMove={draw}
          onPointerUp={() => { last.current = null }} onPointerCancel={() => { last.current = null }} />
        <div className="flex gap-2">
          <Button type="button" disabled={!inked || upload.isPending} onClick={saveDrawn}>Save drawn signature</Button>
          <Button type="button" variant="outline" disabled={!inked} onClick={clear}>Clear</Button>
        </div>
      </div>
      <div className="space-y-1.5">
        <Label htmlFor="sig-file">Or upload an image</Label>
        <Input id="sig-file" type="file" className="w-72" accept="image/png,image/jpeg" disabled={upload.isPending}
          onChange={(e) => { const f = e.target.files?.[0]; if (f) upload.mutate(f); e.target.value = '' }} />
      </div>
      {error && <p role="alert" className="text-sm text-destructive">{error.message}</p>}
    </section>
  )
}
