import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Check, Copy } from 'lucide-react'
import { useMemo, useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { done, ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { ActiveBadge, EmptyState, MessageStrip, PageHeader } from '@/components/page'
import { RowActions } from '@/components/row-actions'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { formatDateTime } from '@/lib/format'
import { GuidePanel } from '@/components/guide'
import { webhooks as guide } from '@/help/integrations'

type Endpoint = components['schemas']['Endpoint']
type Delivery = components['schemas']['Delivery']
type Draft = { id?: string; url: string; description: string; events: string[] }
const blank: Draft = { url: '', description: '', events: [] }

/** Shows a signing secret once. The server keeps it only to sign, and never returns it again. */
function SecretDialog({ secret, onClose }: { secret: string; onClose: () => void }) {
  const [copied, setCopied] = useState(false)
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Signing secret</DialogTitle>
          <DialogDescription>Copy it now. It is shown once. Your receiver uses it to check that a call really came from Atlas.</DialogDescription>
        </DialogHeader>
        <div className="flex items-center gap-2">
          <code aria-label="Signing secret" className="min-w-0 flex-1 rounded-dense bg-muted px-3 py-2 font-mono text-sm break-all select-all">{secret}</code>
          <Button variant="outline" onClick={() => void navigator.clipboard.writeText(secret).then(() => setCopied(true))}>
            {copied ? <Check className="size-4" aria-hidden /> : <Copy className="size-4" aria-hidden />}{copied ? 'Copied' : 'Copy'}
          </Button>
        </div>
        <DialogFooter><Button onClick={onClose}>Done</Button></DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function Deliveries({ endpoint, onClose }: { endpoint: Endpoint; onClose: () => void }) {
  const qc = useQueryClient()
  const list = useQuery({ queryKey: ['webhook-deliveries', endpoint.id], queryFn: () => ok(api.GET('/webhook-endpoints/{id}/deliveries', { params: { path: { id: endpoint.id } } })) })
  const retry = useMutation({
    mutationFn: (d: Delivery) => done(api.POST('/webhook-deliveries/{id}/retry', { params: { path: { id: d.id } } })),
    onSuccess: () => { toast.success('Queued to send again'); return qc.invalidateQueries({ queryKey: ['webhook-deliveries', endpoint.id] }) },
    onError: (e) => toast.error(e.message),
  })
  const columns = useMemo<GridColumn<Delivery>[]>(() => [
    { id: 'created', header: 'Created', value: (d) => d.created_at, render: (d) => formatDateTime(d.created_at) },
    { id: 'type', header: 'Event', kind: 'mono', value: (d) => d.event_type },
    { id: 'status', header: 'Status', value: (d) => d.status, render: (d) => <span className={d.status === 'succeeded' ? 'font-semibold text-success' : d.status === 'failed' ? 'font-semibold text-destructive' : 'text-muted-foreground'}>{d.status === 'pending' && d.attempts > 0 ? 'Retrying' : d.status[0].toUpperCase() + d.status.slice(1)}</span> },
    { id: 'attempts', header: 'Attempts', kind: 'number', value: (d) => d.attempts },
    { id: 'detail', header: 'Detail', value: (d) => d.last_error ?? '', render: (d) => <span className="line-clamp-2 text-muted-foreground">{d.last_error ?? (d.response_status ? `Answered ${d.response_status}` : '')}</span> },
    { id: 'actions', header: 'Actions', value: () => '', render: (d) => (d.status === 'failed'
      ? <Button size="sm" variant="outline" disabled={retry.isPending} onClick={() => retry.mutate(d)}>Send again</Button> : null) },
  ], [retry])
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-4xl">
        <DialogHeader>
          <DialogTitle>Delivery log</DialogTitle>
          <DialogDescription className="break-all">{endpoint.url}. The newest 100 deliveries.</DialogDescription>
        </DialogHeader>
        <DataGrid cards caption="Webhook deliveries" columns={columns} rows={list.data} getRowId={(d) => d.id} loading={list.isFetching} error={list.error} onRetry={() => list.refetch()} columnPicker={false}
          empty={<EmptyState title="Nothing sent yet" hint="Deliveries appear here when a subscribed event happens." />} />
      </DialogContent>
    </Dialog>
  )
}

export default function Webhooks() {
  const qc = useQueryClient()
  const [draft, setDraft] = useState<Draft>()
  const [secret, setSecret] = useState<string>()
  const [logFor, setLogFor] = useState<Endpoint>()
  const endpoints = useQuery({ queryKey: ['webhook-endpoints'], queryFn: () => ok(api.GET('/webhook-endpoints')) })
  const events = useQuery({ queryKey: ['webhook-events'], queryFn: () => ok(api.GET('/webhook-events')) })
  const refresh = () => qc.invalidateQueries({ queryKey: ['webhook-endpoints'] })

  const save = useMutation({
    mutationFn: async (d: Draft) => {
      const body = { url: d.url.trim(), description: d.description.trim() || undefined, event_types: d.events }
      return d.id
        ? ok(api.PATCH('/webhook-endpoints/{id}', { params: { path: { id: d.id } }, body }))
        : ok(api.POST('/webhook-endpoints', { body }))
    },
    onSuccess: (r, d) => { toast.success(d.id ? 'Endpoint saved' : 'Endpoint added'); setDraft(undefined); setSecret(r.secret ?? undefined); return refresh() },
  })
  const change = useMutation({
    mutationFn: ({ e, patch }: { e: Endpoint; patch: { active?: boolean; rotate_secret?: boolean } }) => ok(api.PATCH('/webhook-endpoints/{id}', { params: { path: { id: e.id } }, body: patch })),
    onSuccess: (r, { patch }) => { toast.success(patch.rotate_secret ? 'Secret replaced' : patch.active ? 'Endpoint switched on' : 'Endpoint switched off'); setSecret(r.secret ?? undefined); return refresh() },
    onError: (e) => toast.error(e.message),
  })

  const columns = useMemo<GridColumn<Endpoint>[]>(() => [
    { id: 'url', header: 'Address', value: (e) => e.url, render: (e) => (
      <div className="min-w-0"><p className="truncate font-mono text-sm">{e.url}</p>{e.description && <p className="truncate text-xs text-muted-foreground">{e.description}</p>}</div>) },
    { id: 'events', header: 'Events', value: (e) => e.event_types.join(', '), render: (e) => <span className="text-muted-foreground">{e.event_types.length} of {events.data?.length ?? '…'}</span> },
    { id: 'status', header: 'Status', value: (e) => (e.active ? 'Active' : 'Off'), render: (e) => (
      <div><ActiveBadge active={e.active} />{e.consecutive_failures > 0 && <p className="text-xs text-destructive">{e.consecutive_failures} failed in a row</p>}</div>) },
    { id: 'actions', header: 'Actions', value: () => '', render: (e) => (
      <RowActions label={`Actions for ${e.url}`} actions={[
        { label: 'Delivery log', onSelect: () => setLogFor(e) },
        { label: 'Edit', onSelect: () => { save.reset(); setDraft({ id: e.id, url: e.url, description: e.description ?? '', events: e.event_types }) } },
        { label: e.active ? 'Switch off' : 'Switch on', onSelect: () => change.mutate({ e, patch: { active: !e.active } }), disabled: change.isPending },
        { label: 'Replace secret', onSelect: () => change.mutate({ e, patch: { rotate_secret: true } }), disabled: change.isPending },
      ]} />) },
  ], [change, events.data, save])

  const toggleEvent = (d: Draft, ev: string, on: boolean) => ({ ...d, events: on ? [...d.events, ev] : d.events.filter((x) => x !== ev) })
  return (
    <div className="space-y-6">
      <PageHeader title="Webhooks" description="Tell other systems when something happens in Atlas. Each call is signed so the receiver can trust it, and failed calls are retried."
        actions={<Button onClick={() => { save.reset(); setDraft(blank) }}>Add endpoint</Button>} />
      <GuidePanel topic={guide} onUseExample={() => { save.reset(); setDraft({ url: 'https://wms.example.com/hooks/atlas', description: 'Warehouse system', events: ['purchase_order.approved'] }) }} />
      <MessageStrip tone="info" title="Verify every call">
        Each request carries an <code className="font-mono">Atlas-Signature</code> header: <code className="font-mono">t=&lt;time&gt;,v1=&lt;HMAC-SHA256 of "time.body" with your secret&gt;</code>.
        Reject calls with an old time, and use <code className="font-mono">Atlas-Event-Id</code> to ignore a call you already handled.
      </MessageStrip>
      <DataGrid cards caption="Webhook endpoints" columns={columns} rows={endpoints.data} getRowId={(e) => e.id} loading={endpoints.isFetching} error={endpoints.error} onRetry={() => endpoints.refetch()} columnPicker={false}
        empty={<EmptyState title="No endpoints yet" hint="Add an address to start receiving events such as an approved purchase order." />} />
      <FormDialog title={draft?.id ? 'Edit endpoint' : 'Add endpoint'} open={!!draft} onOpenChange={(o) => !o && setDraft(undefined)}
        onSubmit={() => draft && save.mutate(draft)} pending={save.isPending} error={save.error} submitLabel="Save endpoint" disabled={!draft?.url.trim() || !draft?.events.length}>
        {draft && (
          <div className="space-y-4">
            <Field label="Address" htmlFor="wh-url" hint="Must start with https://"><Input id="wh-url" type="url" value={draft.url} maxLength={2000} required placeholder="https://example.com/hooks/atlas" onChange={(e) => setDraft({ ...draft, url: e.target.value })} /></Field>
            <Field label="Description" htmlFor="wh-desc" hint="Optional, for your own reference"><Input id="wh-desc" value={draft.description} maxLength={200} onChange={(e) => setDraft({ ...draft, description: e.target.value })} /></Field>
            <fieldset className="space-y-2">
              <legend className="text-sm font-medium">Events</legend>
              {(events.data ?? []).map((ev) => (
                <div key={ev} className="flex items-center gap-2">
                  <Checkbox id={`wh-ev-${ev}`} checked={draft.events.includes(ev)} onCheckedChange={(c) => setDraft(toggleEvent(draft, ev, !!c))} />
                  <Label htmlFor={`wh-ev-${ev}`} className="font-mono text-sm font-normal">{ev}</Label>
                </div>
              ))}
            </fieldset>
          </div>
        )}
      </FormDialog>
      {secret && <SecretDialog secret={secret} onClose={() => setSecret(undefined)} />}
      {logFor && <Deliveries endpoint={logFor} onClose={() => setLogFor(undefined)} />}
    </div>
  )
}
