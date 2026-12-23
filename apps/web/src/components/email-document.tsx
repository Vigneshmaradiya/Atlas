import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Mail } from 'lucide-react'
import { useMemo, useState } from 'react'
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

export type DocType = 'purchase_order' | 'quotation' | 'sales_order' | 'customer_invoice'
const READ: Record<DocType, string> = { purchase_order: 'purchase_order.read', quotation: 'quotation.read', sales_order: 'sales_order.read', customer_invoice: 'customer_invoice.read' }

const split = (s: string) => s.split(/[,;\s]+/).filter(Boolean)

export function EmailStatus({ m }: { m: EmailMessage }) {
  const tone = m.status === 'sent' ? 'success' : m.status === 'failed' ? 'destructive' : 'warning'
  return <StatusPill tone={tone}>{m.status === 'queued' && m.attempts > 0 ? 'Retrying' : m.status[0].toUpperCase() + m.status.slice(1)}</StatusPill>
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
  const [draft, setDraft] = useState<{ to: string; cc: string; subject: string; message: string }>()
  // One key per opening of the dialog: a double click or a retry after a lost answer cannot send twice.
  const [key] = useState(() => crypto.randomUUID())
  const f = draft ?? (ctx.data ? { to: ctx.data.to ?? '', cc: '', subject: ctx.data.subject, message: ctx.data.message } : undefined)
  const set = (k: 'to' | 'cc' | 'subject' | 'message', v: string) => f && setDraft({ ...f, [k]: v })
  const send = useMutation({
    mutationFn: () => ok(api.POST('/email/messages', {
      params: { header: { 'Idempotency-Key': key } },
      body: { doc_type: docType, doc_id: docId, to: split(f!.to), cc: split(f!.cc), subject: f!.subject, message: f!.message },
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
      {f && ctx.data && (<>
        <Field label="To" htmlFor="em-to" hint={ctx.data.to ? `Suggested from ${ctx.data.partner_name}'s contact. Check it, change it, or add more (separate with commas).` : `${ctx.data.partner_name} has no e-mail address on file. Type one.`}>
          <Input id="em-to" type="text" inputMode="email" autoComplete="off" required value={f.to} onChange={(e) => set('to', e.target.value)} />
        </Field>
        <Field label="Cc" htmlFor="em-cc"><Input id="em-cc" type="text" inputMode="email" autoComplete="off" value={f.cc} onChange={(e) => set('cc', e.target.value)} /></Field>
        <Field label="Subject" htmlFor="em-subject"><Input id="em-subject" required maxLength={200} value={f.subject} onChange={(e) => set('subject', e.target.value)} /></Field>
        <Field label="Message" htmlFor="em-message" hint={`Atlas adds a plain-text summary of ${ctx.data.number} (details and lines) below your message.`}>
          <Textarea id="em-message" rows={6} maxLength={10000} value={f.message} onChange={(e) => set('message', e.target.value)} />
        </Field>
        <MessageStrip tone="info">No PDF is attached in this version: the recipient gets the summary as text. To send the full printed layout, use Print, save as PDF and send that yourself.</MessageStrip>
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
      <DataGrid cards caption="Sent e-mails" columns={columns} rows={q.data} getRowId={(m) => m.id} loading={q.isFetching} error={q.error} onRetry={() => q.refetch()} columnPicker={false}
        empty={<EmptyState title="Nothing sent yet" hint="Use Email at the top of the page to send this document." />} />
    </Section>
  )
}
