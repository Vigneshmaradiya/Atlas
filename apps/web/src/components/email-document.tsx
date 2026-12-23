import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Mail } from 'lucide-react'
import { useMemo, useRef, useState } from 'react'
import { Link } from 'react-router'
import { toast } from 'sonner'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { DataGrid } from '@/components/data-grid/DataGrid'
import { Field, FormDialog } from '@/components/form'
import { EmptyState, MessageStrip, Section } from '@/components/page'
import { StatusPill } from '@/components/pills'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Textarea } from '@/components/ui/textarea'
import { emailColumns } from '@/lib/email-columns'
import { useMe } from '@/shell/me'
import type { EmailMessage } from '@/lib/email-columns'

export type DocType = 'purchase_order' | 'quotation' | 'sales_order' | 'customer_invoice' | 'supplier_statement'
const READ: Record<DocType, string> = { purchase_order: 'purchase_order.read', quotation: 'quotation.read', sales_order: 'sales_order.read', customer_invoice: 'customer_invoice.read', supplier_statement: 'finance.read' }

const split = (s: string) => s.split(/[,;\s]+/).filter(Boolean)

export function EmailStatus({ m }: { m: EmailMessage }) {
  const tone = m.status === 'sent' ? 'success' : m.status === 'failed' ? 'destructive' : 'warning'
  return <StatusPill tone={tone}>{m.status === 'queued' && m.attempts > 0 ? 'Retrying' : m.status[0].toUpperCase() + m.status.slice(1)}</StatusPill>
}

/** Sends a sent or failed e-mail again, the same recipients, text and PDF. Shown to people who may send that kind of document. */
export function ResendButton({ m }: { m: EmailMessage }) {
  const { can } = useMe()
  const qc = useQueryClient()
  // One key until the send went through: a double click or a retry after a lost answer queues one mail; the next deliberate click gets a new key.
  const key = useRef<string>(undefined)
  const send = useMutation({
    mutationFn: () => {
      key.current ??= crypto.randomUUID()
      return ok(api.POST('/email/messages/resend', { params: { header: { 'Idempotency-Key': key.current } }, body: { message_id: m.id } }))
    },
    onSuccess: () => { key.current = undefined; toast.success('E-mail queued again. Its status shows in the list.'); void qc.invalidateQueries({ queryKey: ['emails'] }) },
    onError: (e) => toast.error(e.message),
  })
  const read = READ[m.doc_type as DocType]
  if (m.status === 'queued' || !read || !can('email.send') || !can(read)) return null
  return <Button size="sm" variant="outline" aria-label={`Send again: ${m.subject}`} disabled={send.isPending} onClick={() => send.mutate()}>{send.isPending ? 'Sending…' : 'Send again'}</Button>
}

/** Shown while e-mails are queued and no worker has looked for work lately: nothing will be sent until one runs. */
export function WorkerWarning() {
  const { can } = useMe()
  const q = useQuery({
    queryKey: ['email-status'], enabled: can('email.send') || can('email.manage'),
    queryFn: () => ok(api.GET('/email/status')), refetchInterval: 5000,
  })
  if (!q.data?.worker_waiting) return null
  return <MessageStrip tone="warning">Waiting for the background worker. Start it with: <code>cargo run -p atlas-worker</code>, or check docker compose.</MessageStrip>
}

/** The Email action of a document page: opens the dialog. Shown only to people who may send and see this kind of document. */
export function EmailButton({ docType, docId }: { docType: DocType; docId: string }) {
  const { can } = useMe()
  const [open, setOpen] = useState(false)
  if (!can('email.send') || !can(READ[docType])) return null
  return (
    <>
      <Button variant="outline" onClick={() => setOpen(true)}><Mail className="size-4" aria-hidden />Email</Button>
      {open && <EmailDialog docType={docType} docId={docId} onClose={() => setOpen(false)} />}
    </>
  )
}

function EmailDialog({ docType, docId, onClose }: { docType: DocType; docId: string; onClose: () => void }) {
  const qc = useQueryClient()
  const { can } = useMe()
  const ctx = useQuery({ queryKey: ['email-context', docType, docId], queryFn: () => ok(api.GET('/email/context', { params: { query: { doc_type: docType, doc_id: docId } } })), staleTime: 0, gcTime: 0 })
  const [draft, setDraft] = useState<{ to: string; cc: string; subject: string; message: string; pdf: boolean }>()
  // One key per opening of the dialog: a double click or a retry after a lost answer cannot send twice.
  const [key] = useState(() => crypto.randomUUID())
  const f = draft ?? (ctx.data ? { to: ctx.data.to ?? '', cc: '', subject: ctx.data.subject, message: ctx.data.message, pdf: true } : undefined)
  const set = (k: 'to' | 'cc' | 'subject' | 'message', v: string) => f && setDraft({ ...f, [k]: v })
  const send = useMutation({
    mutationFn: () => ok(api.POST('/email/messages', {
      params: { header: { 'Idempotency-Key': key } },
      body: { doc_type: docType, doc_id: docId, to: split(f!.to), cc: split(f!.cc), subject: f!.subject, message: f!.message, attach_pdf: f!.pdf },
    })),
    onSuccess: () => { toast.success('E-mail queued. Its status shows under Sent e-mails.'); void qc.invalidateQueries({ queryKey: ['emails', docId] }); onClose() },
  })
  return (
    <FormDialog open onOpenChange={(o) => !o && onClose()} title="Email this document" wide
      description="Sent from your organisation's own mail account. Only the addresses below receive it."
      onSubmit={() => send.mutate()} pending={send.isPending} error={send.error} submitLabel="Send e-mail" disabled={!f || !ctx.data?.configured}>
      {ctx.error && <MessageStrip tone="error">{ctx.error.message}</MessageStrip>}
      {ctx.data && !ctx.data.configured && (
        <MessageStrip tone="warning">E-mail is not set up for this organisation. {can('email.manage') ? <Link className="underline" to="/email">Set it up in Administration</Link> : 'Ask an administrator to set it up in Administration > E-mail.'}</MessageStrip>
      )}
      {f && ctx.data && f.pdf && ctx.data.unsupported_characters.length > 0 && (
        <MessageStrip tone="warning">
          The PDF cannot draw these characters, so they print as "?" in it: <strong>{ctx.data.unsupported_characters.join(' ')}{ctx.data.unsupported_more > 0 && ` ... and ${ctx.data.unsupported_more} more`}</strong>. The e-mail text shows them correctly. Untick Attach PDF to send without it.
        </MessageStrip>
      )}
      {f && ctx.data && (<>
        <Field label="To" htmlFor="em-to" hint={ctx.data.to ? `Suggested from ${ctx.data.partner_name}'s contact. Check it, change it, or add more (separate with commas).` : `${ctx.data.partner_name} has no e-mail address on file. Type one.`}>
          <Input id="em-to" type="text" inputMode="email" autoComplete="off" required value={f.to} onChange={(e) => set('to', e.target.value)} />
        </Field>
        <Field label="Cc" htmlFor="em-cc"><Input id="em-cc" type="text" inputMode="email" autoComplete="off" value={f.cc} onChange={(e) => set('cc', e.target.value)} /></Field>
        <Field label="Subject" htmlFor="em-subject"><Input id="em-subject" required maxLength={200} value={f.subject} onChange={(e) => set('subject', e.target.value)} /></Field>
        <Field label="Message" htmlFor="em-message" hint={`Atlas adds a plain-text summary of ${ctx.data.number} (details and lines) below your message, so it can be read without opening the PDF.`}>
          <Textarea id="em-message" rows={6} maxLength={10000} value={f.message} onChange={(e) => set('message', e.target.value)} />
        </Field>
        <label className="flex items-start gap-3 text-sm">
          <input type="checkbox" className="mt-0.5 size-4" checked={f.pdf} onChange={(e) => setDraft({ ...f, pdf: e.target.checked })} />
          <span><span className="font-medium">Attach PDF</span><span className="block text-muted-foreground">The document as a PDF, made when you press Send and kept with the e-mail. It carries the letterhead, lines, totals and who signed.</span></span>
        </label>
      </>)}
    </FormDialog>
  )
}

/** The "Sent e-mails" list of one document, newest first. Hidden from people who cannot send. */
export function SentEmails({ docType, docId }: { docType: DocType; docId: string }) {
  const { can } = useMe()
  const allowed = can('email.send') && can(READ[docType])
  const q = useQuery({
    queryKey: ['emails', docId], enabled: allowed,
    queryFn: () => ok(api.GET('/email/messages', { params: { query: { doc_type: docType, doc_id: docId } } })),
    // A queued mail changes status in the worker: look again while one is waiting.
    refetchInterval: (s) => (s.state.data?.some((m) => m.status === 'queued') ? 3000 : false),
  })
  const columns = useMemo(() => emailColumns(false), [])
  if (!allowed) return null
  return (
    <Section title="Sent e-mails" description="Every e-mail sent about this document, with its delivery status.">
      <WorkerWarning />
      <DataGrid cards caption="Sent e-mails" columns={columns} rows={q.data} getRowId={(m) => m.id} loading={q.isFetching} error={q.error} onRetry={() => q.refetch()} columnPicker={false}
        empty={<EmptyState title="Nothing sent yet" hint="Use Email at the top of the page to send this document." />} />
    </Section>
  )
}
