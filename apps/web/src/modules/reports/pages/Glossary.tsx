import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Pencil } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { OptionSelect } from '@/components/controls'
import { Field } from '@/components/form'
import { EmptyState, ErrorState, MessageStrip, PageHeader, Section } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { Textarea } from '@/components/ui/textarea'
import { formatDate } from '@/lib/format'
import { lineDiff } from '@/lib/line-diff'
import { Markdown } from '@/lib/markdown'
import { useMe } from '@/shell/me'
import { cn } from 'cn'

const MAX = 20000

function Editor({ base, initial, onDone }: { base: number; initial: string; onDone: () => void }) {
  const qc = useQueryClient()
  const [body, setBody] = useState(initial)
  const [note, setNote] = useState('')
  const save = useMutation({
    mutationFn: () => ok(api.PUT('/glossary', { body: { body, note: note.trim() || null, base_version: base } })),
    onSuccess: (v) => { toast.success(`Saved as version ${v.version}`); void qc.invalidateQueries({ queryKey: ['glossary'] }); onDone() },
  })
  return (
    <form className="space-y-4" onSubmit={(e) => { e.preventDefault(); save.mutate() }}>
      <Field label="Glossary (markdown)" htmlFor="gl-body" hint="Headings (#), bullets (-), **bold** and `code`. Ask Atlas reads this text, so write definitions of terms and metrics as plain statements.">
        <Textarea id="gl-body" rows={16} maxLength={MAX} value={body} onChange={(e) => setBody(e.target.value)} className="font-mono" />
      </Field>
      <p className="text-xs text-muted-foreground">{body.length.toLocaleString('en-IN')} of {MAX.toLocaleString('en-IN')} characters</p>
      <Field label="What changed (optional)" htmlFor="gl-note"><Input id="gl-note" maxLength={200} value={note} onChange={(e) => setNote(e.target.value)} /></Field>
      {save.error && <MessageStrip tone="error">{save.error.message}</MessageStrip>}
      <div className="flex gap-2">
        <Button type="submit" disabled={save.isPending}>Save new version</Button>
        <Button type="button" variant="outline" onClick={onDone}>Cancel</Button>
      </div>
    </form>
  )
}

function Compare({ versions }: { versions: number[] }) {
  const [to, setTo] = useState(String(versions[0]))
  const [from, setFrom] = useState(String(versions[1] ?? versions[0]))
  const a = useQuery({ queryKey: ['glossary', 'version', from], queryFn: () => ok(api.GET('/glossary/versions/{version}', { params: { path: { version: Number(from) } } })) })
  const b = useQuery({ queryKey: ['glossary', 'version', to], queryFn: () => ok(api.GET('/glossary/versions/{version}', { params: { path: { version: Number(to) } } })) })
  const opts = versions.map((v) => ({ value: String(v), label: `Version ${v}` }))
  const lines = a.data && b.data ? lineDiff(a.data.body, b.data.body) : []
  const changed = lines.filter((l) => l.kind !== 'same').length
  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-end gap-4">
        <Field label="From"><OptionSelect label="From version" value={from} onChange={setFrom} options={opts} /></Field>
        <Field label="To"><OptionSelect label="To version" value={to} onChange={setTo} options={opts} /></Field>
      </div>
      {a.error || b.error ? <ErrorState error={(a.error ?? b.error)!} /> : !a.data || !b.data ? <Skeleton className="h-24 w-full" /> : changed === 0 ? (
        <p className="text-sm text-muted-foreground">These two versions are the same.</p>
      ) : (
        <div role="group" aria-label={`Changes from version ${from} to version ${to}`} className="overflow-x-auto rounded-card bg-card font-mono text-sm shadow-soft ring-1 ring-border/70">
          {lines.map((l, i) => (
            <div key={i} className={cn('flex gap-3 whitespace-pre-wrap px-4 py-0.5', l.kind === 'added' && 'bg-success-soft text-foreground', l.kind === 'removed' && 'bg-destructive-soft text-foreground')}>
              <span aria-hidden className="w-3 shrink-0 select-none">{l.kind === 'added' ? '+' : l.kind === 'removed' ? '−' : ' '}</span>
              <span className="sr-only">{l.kind === 'added' ? 'Added: ' : l.kind === 'removed' ? 'Removed: ' : ''}</span>
              <span className="min-w-0 flex-1 break-words">{l.text || ' '}</span>
            </div>
          ))}
        </div>
      )}
    </div>
  )
}

export default function Glossary() {
  const { can } = useMe()
  const [editing, setEditing] = useState(false)
  const cur = useQuery({ queryKey: ['glossary'], queryFn: () => ok(api.GET('/glossary')) })
  const hist = useQuery({ queryKey: ['glossary', 'history'], queryFn: () => ok(api.GET('/glossary/versions')) })
  const writer = can('glossary.write')
  return (
    <div className="space-y-6">
      <PageHeader title="Company glossary" description="Definitions of your terms and metrics, in one document with a history. Ask Atlas reads the current version so its answers use your words."
        actions={writer && cur.data && cur.data.version > 0 && !editing && <Button variant="outline" onClick={() => setEditing(true)}><Pencil className="size-4" aria-hidden />Edit</Button>} />
      {cur.error ? <ErrorState error={cur.error} onRetry={() => void cur.refetch()} /> : cur.isPending ? <Skeleton className="h-48 w-full" /> : editing ? (
        <Editor base={cur.data.version} initial={cur.data.body} onDone={() => setEditing(false)} />
      ) : cur.data.version === 0 ? (
        <EmptyState title="No glossary yet" hint={writer ? 'Write the first version: what you mean by margin, open order, lead time and the other terms people argue about.' : 'An administrator has not written one yet.'} action={writer ? <Button onClick={() => setEditing(true)}>Write the glossary</Button> : undefined} />
      ) : (
        <section aria-label="Current glossary" className="space-y-3 rounded-card bg-card p-5 shadow-soft ring-1 ring-border/70">
          <p className="text-xs text-muted-foreground">Version {cur.data.version}{cur.data.author ? `, saved by ${cur.data.author}` : ''}{cur.data.created_at ? ` on ${formatDate(cur.data.created_at)}` : ''}{cur.data.note ? `: ${cur.data.note}` : ''}</p>
          <Markdown text={cur.data.body} />
        </section>
      )}
      {hist.data && hist.data.length > 0 && (
        <Section title="History" description="Every save is a new version; nothing is overwritten.">
          <ul className="divide-y rounded-card bg-card shadow-soft ring-1 ring-border/70">
            {hist.data.map((h) => (
              <li key={h.version} className="flex flex-wrap items-center justify-between gap-2 px-4 py-2 text-sm">
                <span className="font-medium">Version {h.version}</span>
                <span className="min-w-0 flex-1 truncate text-muted-foreground">{h.note ?? ''}</span>
                <span className="text-muted-foreground">{h.author ? `${h.author}, ` : ''}{formatDate(h.created_at)}</span>
              </li>
            ))}
          </ul>
        </Section>
      )}
      {hist.data && hist.data.length > 1 && (
        <Section title="Compare versions" description="Lines added are marked + and lines removed −.">
          <Compare versions={hist.data.map((h) => h.version)} />
        </Section>
      )}
    </div>
  )
}
