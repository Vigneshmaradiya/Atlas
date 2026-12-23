import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState, type ReactNode } from 'react'
import { toast } from 'sonner'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import type { components } from '@/api/schema'
import { ErrorState, MessageStrip, PageHeader, TableSkeleton } from '@/components/page'
import { Field } from '@/components/form'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { GuidePanel } from '@/components/guide'
import { ai as guide } from '@/help/integrations'
import { OptionSelect } from '@/components/controls'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { cn } from '@/lib/utils'

type Settings = components['schemas']['Settings']
type Input = components['schemas']['SettingsInput']
type Model = components['schemas']['ModelInfo']

const CUSTOM = 'custom'
const isCustom = (p: string) => p === 'openai_compatible' || p === 'local'

const toInput = (s: Settings): Input => ({
  enabled: s.enabled, provider: s.provider, base_url: s.base_url ?? '', model: s.model ?? '',
  api_key_env: s.api_key_env ?? '', api_key: '', clear_api_key: false, extra_header_name: s.extra_header_name ?? '',
  monthly_request_cap: s.monthly_request_cap, allow_private_endpoint: s.allow_private_endpoint,
  max_tokens: s.max_tokens, user_hourly_limit: s.user_hourly_limit,
  price_input_per_m: s.price_input_per_m ?? '', price_output_per_m: s.price_output_per_m ?? '',
})

function Step({ n, title, children }: { n: number; title: string; children: ReactNode }) {
  return (
    <section className="space-y-4 rounded-card border bg-card p-5">
      <h2 className="flex items-center gap-3 text-base font-semibold">
        <span aria-hidden className="grid size-7 shrink-0 place-items-center rounded-full bg-primary/10 text-sm text-primary">{n}</span>
        {title}
      </h2>
      {children}
    </section>
  )
}

function Form({ settings, example }: { settings: Settings; example: boolean }) {
  const qc = useQueryClient()
  const providers = useQuery({ queryKey: ['ai-providers'], queryFn: () => ok(api.GET('/ai/providers')) })
  const [form, setForm] = useState<Input>(() => (example ? { ...toInput(settings), monthly_request_cap: 500, user_hourly_limit: 20, max_tokens: 1024 } : toInput(settings)))
  const [models, setModels] = useState<Model[] | null>(null)
  const set = <K extends keyof Input>(k: K, v: Input[K]) => setForm((f) => ({ ...f, [k]: v }))
  const custom = isCustom(form.provider)
  const preset = providers.data?.find((p) => p.id === form.provider)
  // A saved key is only used for the provider and address it was saved with; changing either means entering it again.
  const keyCarries = settings.api_key_source === 'stored' && form.provider === settings.provider
    && (!custom || ((form.base_url ?? '').replace(/\/$/, '') === (settings.base_url ?? '').replace(/\/$/, '') && (form.extra_header_name ?? '') === (settings.extra_header_name ?? '')))
  const typedKey = (form.api_key ?? '').trim() !== ''

  const probeBody = () => ({
    provider: form.provider, base_url: custom ? form.base_url : null, api_key: form.api_key || null,
    allow_private_endpoint: custom && form.allow_private_endpoint, extra_header_name: custom ? form.extra_header_name || null : null, model: form.model || null,
  })
  const connect = useMutation({
    mutationFn: () => ok(api.POST('/ai/models', { body: probeBody() })),
    onSuccess: (r) => setModels(r.ok ? r.models : null),
  })
  const test = useMutation({ mutationFn: () => ok(api.POST('/ai/test', { body: probeBody() })) })
  const body = (extra?: Partial<Input>): Input => ({
    ...form, ...extra,
    // A preset has one address and never a private one; the server enforces it, the form just does not send leftovers.
    base_url: custom || (form.provider === 'anthropic' && form.provider === settings.provider) ? form.base_url : '',
    allow_private_endpoint: custom && form.allow_private_endpoint,
    extra_header_name: custom ? form.extra_header_name : '',
  })
  const saved = (s: Settings, message: string) => {
    qc.setQueryData(['ai-settings'], s)
    setForm(toInput(s))
    toast.success(message)
    return qc.invalidateQueries({ queryKey: ['ai-status'] })
  }
  const save = useMutation({
    mutationFn: () => ok(api.PUT('/ai/settings', { body: body() })),
    onSuccess: (s) => saved(s, s.enabled ? 'AI is on for your organisation' : 'AI is off'),
  })
  const removeKey = useMutation({
    // A provider with a fixed address cannot run without a key, so removing it also switches AI off.
    mutationFn: () => ok(api.PUT('/ai/settings', { body: { ...toInput(settings), enabled: settings.enabled && custom, clear_api_key: true } })),
    onSuccess: (s) => saved(s, custom ? 'The saved key was removed' : 'The saved key was removed and AI is off'),
  })
  const pickProvider = (v: string) => {
    const next = v === CUSTOM ? (settings.provider === 'local' ? 'local' : 'openai_compatible') : v
    setForm((f) => ({ ...f, provider: next, base_url: next === settings.provider ? settings.base_url ?? '' : '', model: '', allow_private_endpoint: isCustom(next) ? f.allow_private_endpoint : false }))
    setModels(null); connect.reset(); test.reset()
  }
  const q = (form.model ?? '').toLowerCase()
  const shown = (models ?? []).filter((m) => `${m.id} ${m.name ?? ''}`.toLowerCase().includes(q)).slice(0, 200)
  const canConnect = custom ? !!(form.base_url ?? '').trim() : typedKey || keyCarries || settings.api_key_source === 'env'

  return (
    <form className="max-w-2xl space-y-5" onSubmit={(e) => { e.preventDefault(); save.mutate() }}>
      <MessageStrip tone="info">
        When AI is on, the question a person types and the records the assistant reads to answer it (only what that person may already see)
        are sent to the provider you choose below. Atlas sends nothing else and has no telemetry. Atlas does not train on your data;
        what the provider does with it is set by your agreement with them, so use a local model if the data must not leave your network.
        AI is optional, is off by default, cannot change anything, and every request is recorded in the audit log.
      </MessageStrip>
      <label className="flex flex-wrap items-center gap-3 text-sm font-medium">
        <input id="ai-enabled" type="checkbox" role="switch" className="size-4" checked={form.enabled} onChange={(e) => set('enabled', e.target.checked)} />
        Turn on AI for this organisation
        <Badge variant={settings.enabled ? 'success' : 'neutral'}>{settings.enabled ? 'On' : 'Off'}</Badge>
      </label>

      <Step n={1} title="Provider">
        <Field label="Provider" htmlFor="ai-provider" hint={custom ? 'Any server that speaks the OpenAI chat format: a hosted service, or a model on your own network such as Ollama, LM Studio or vLLM.' : preset ? `Atlas will call ${preset.base_url}.` : undefined}>
          <OptionSelect id="ai-provider" label="Provider" className="w-full" value={custom ? CUSTOM : form.provider} onChange={pickProvider}
            options={[...(providers.data ?? []).map((p) => ({ value: p.id, label: p.label })), { value: CUSTOM, label: 'Custom model (OpenAI-compatible or local)' }]} />
        </Field>
      </Step>

      <Step n={2} title="Key">
        {custom && (
          <>
            <Field label="Endpoint" htmlFor="ai-url" hint="The base address of an OpenAI-compatible API, for example https://api.example.com/v1 or http://localhost:11434/v1.">
              <Input id="ai-url" value={form.base_url ?? ''} onChange={(e) => { set('base_url', e.target.value); setModels(null) }} placeholder="https://" autoComplete="off" />
            </Field>
            <label className="flex items-start gap-3 text-sm">
              <input type="checkbox" className="mt-0.5 size-4" checked={form.allow_private_endpoint} onChange={(e) => set('allow_private_endpoint', e.target.checked)} />
              Allow a private-network or plain http address (for a local model)
            </label>
          </>
        )}
        <Field label={custom ? 'API key (optional)' : 'API key'} htmlFor="ai-secret"
          hint={<>
            {settings.api_key_source === 'stored' && keyCarries && 'A key is saved (encrypted) and is never shown again. Leave this empty to keep it. '}
            {settings.api_key_source === 'stored' && !keyCarries && 'The saved key is used only for the provider and address it was saved with: paste the key again for this one. '}
            {settings.api_key_source === 'stored_unreadable' && 'A key is saved but the server cannot read it (its secret changed): paste the key again. '}
            {settings.api_key_source === 'env' && 'The server already has a key in its environment. Paste one here to use that instead. '}
            {!settings.secrets_key_configured && 'This server has no ATLAS_SECRETS_KEY, so a key cannot be stored here: ask whoever runs Atlas to set it, or use a key variable under Advanced. '}
            The key is encrypted before it is saved.
          </>}>
          <Input id="ai-secret" type="password" value={form.api_key ?? ''} onChange={(e) => { set('api_key', e.target.value); setModels(null) }} autoComplete="new-password" placeholder={settings.api_key_set ? '••••••••' : ''} />
        </Field>
        {custom && (
          <Field label="Extra header name (optional)" htmlFor="ai-header" hint="Some services want the key in a header of their own as well, for example api-key.">
            <Input id="ai-header" value={form.extra_header_name ?? ''} onChange={(e) => set('extra_header_name', e.target.value)} placeholder="api-key" autoComplete="off" />
          </Field>
        )}
        <div className="flex flex-wrap items-center gap-3">
          <Button type="button" variant="outline" disabled={!canConnect || connect.isPending} onClick={() => connect.mutate()}>{connect.isPending ? 'Connecting…' : 'Connect'}</Button>
          {settings.api_key_source === 'stored' && keyCarries && (
            <Button type="button" variant="ghost" disabled={removeKey.isPending} onClick={() => removeKey.mutate()}>Remove key</Button>
          )}
        </div>
        {connect.data?.ok && <MessageStrip tone="success">Connected. {models?.length ? `${models.length} models found: choose one below.` : 'The provider returned no models: type the model id below.'}</MessageStrip>}
        {connect.data && !connect.data.ok && <MessageStrip tone="error" title="Could not load the models">{connect.data.error}<span className="mt-1 block">You can still type the model id below.</span></MessageStrip>}
        {connect.error && <MessageStrip tone="error">{connect.error.message}</MessageStrip>}
        {removeKey.error && <MessageStrip tone="error">{removeKey.error.message}</MessageStrip>}
        <details className="text-sm" open={!!settings.api_key_env}>
          <summary className="cursor-pointer font-medium">Advanced: read the key from a server environment variable</summary>
          <div className="mt-3">
            <Field label="Key variable" htmlFor="ai-key" hint={<>For operators who keep keys out of the database. Set the variable on the server and enter only its name (it must start with ATLAS_AI_KEY_). A key saved above takes precedence. {settings.api_key_env && (settings.api_key_source === 'env' ? 'The server can read it.' : 'The server cannot read it yet.')}</>}>
              <Input id="ai-key" value={form.api_key_env ?? ''} onChange={(e) => set('api_key_env', e.target.value)} placeholder="ATLAS_AI_KEY_MAIN" autoComplete="off" />
            </Field>
          </div>
        </details>
      </Step>

      <Step n={3} title="Model">
        <Field label="Model" htmlFor="ai-model" hint={models ? 'Type to search the list, or type any model id.' : 'Press Connect in step 2 to list the models, or type the model id.'}>
          <Input id="ai-model" value={form.model ?? ''} onChange={(e) => set('model', e.target.value)} autoComplete="off" aria-controls={models ? 'ai-models' : undefined} />
        </Field>
        {models && (
          <div id="ai-models" role="group" aria-label="Available models" className="max-h-56 divide-y overflow-auto rounded-card border">
            {shown.length === 0 && <p className="px-4 py-3 text-sm text-muted-foreground">No model matches “{form.model}”. It will be used as typed.</p>}
            {shown.map((m) => (
              <button key={m.id} type="button" aria-pressed={m.id === form.model} onClick={() => set('model', m.id)} className={cn('flex w-full flex-col items-start px-4 py-2 text-left text-sm hover:bg-muted focus-visible:bg-muted focus-visible:outline-none', m.id === form.model && 'bg-primary/10 font-medium')}>
                <span className="break-all">{m.id}</span>
                {m.name && <span className="text-xs text-muted-foreground">{m.name}</span>}
              </button>
            ))}
          </div>
        )}
        <div className="flex flex-wrap items-center gap-3">
          <Button type="button" variant="outline" disabled={!canConnect || !(form.model ?? '').trim() || test.isPending} onClick={() => test.mutate()}>{test.isPending ? 'Testing…' : 'Test connection'}</Button>
          <span className="text-xs text-muted-foreground">Sends one tiny real request with the key and model above.</span>
        </div>
        {test.data?.ok && <MessageStrip tone="success">The model answered{test.data.reply ? `: “${test.data.reply}”` : '.'}</MessageStrip>}
        {test.data && !test.data.ok && <MessageStrip tone="error" title="The model did not answer">{test.data.error}</MessageStrip>}
        {test.error && <MessageStrip tone="error">{test.error.message}</MessageStrip>}
      </Step>

      <Step n={4} title="Limits">
        <div className="grid gap-5 sm:grid-cols-2">
          <Field label="Requests per month" htmlFor="ai-cap" hint={`Used so far this month: ${settings.used_this_month}.`}>
            <Input id="ai-cap" type="number" min={1} max={1000000} value={form.monthly_request_cap} onChange={(e) => set('monthly_request_cap', Number(e.target.value))} />
          </Field>
          <Field label="Requests per user per hour" htmlFor="ai-hourly">
            <Input id="ai-hourly" type="number" min={1} max={10000} value={form.user_hourly_limit} onChange={(e) => set('user_hourly_limit', Number(e.target.value))} />
          </Field>
        </div>
        <Field label="Answer length limit (tokens)" htmlFor="ai-tokens" hint="The most the model may write per step, 64 to 8192.">
          <Input id="ai-tokens" type="number" min={64} max={8192} value={form.max_tokens} onChange={(e) => set('max_tokens', Number(e.target.value))} />
        </Field>
        <div className="grid gap-5 sm:grid-cols-2">
          <Field label="Price per million input tokens" htmlFor="ai-price-in" hint="Optional. From your provider's price list, in your own currency. Used only to estimate cost.">
            <Input id="ai-price-in" inputMode="decimal" placeholder="for example 2.5" value={form.price_input_per_m ?? ''} onChange={(e) => set('price_input_per_m', e.target.value)} />
          </Field>
          <Field label="Price per million output tokens" htmlFor="ai-price-out">
            <Input id="ai-price-out" inputMode="decimal" placeholder="for example 10" value={form.price_output_per_m ?? ''} onChange={(e) => set('price_output_per_m', e.target.value)} />
          </Field>
        </div>
      </Step>

      {save.error && <MessageStrip tone="error">{save.error.message}</MessageStrip>}
      <Button type="submit" disabled={save.isPending}>Save</Button>
    </form>
  )
}

type UsageRow = components['schemas']['UsageRow']
const n = (v: number) => v.toLocaleString('en-IN')

function UsageTable({ title, rows, cost }: { title: string; rows: UsageRow[]; cost: boolean }) {
  if (!rows.length) return null
  return (
    <div className="space-y-2">
      <h3 className="text-sm font-medium">{title}</h3>
      <Table>
        <TableHeader><TableRow>
          <TableHead>{title.replace('By ', '')}</TableHead><TableHead className="text-right">Model calls</TableHead>
          <TableHead className="text-right">Input tokens</TableHead><TableHead className="text-right">Output tokens</TableHead>
          {cost && <TableHead className="text-right">Estimated cost</TableHead>}
        </TableRow></TableHeader>
        <TableBody>
          {rows.map((r) => (
            <TableRow key={r.label}>
              <TableCell>{r.label}</TableCell><TableCell className="text-right tabular-nums">{n(r.calls)}</TableCell>
              <TableCell className="text-right tabular-nums">{n(r.input_tokens)}</TableCell><TableCell className="text-right tabular-nums">{n(r.output_tokens)}</TableCell>
              {cost && <TableCell className="text-right tabular-nums">{r.cost ?? '-'}</TableCell>}
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

/** Tokens and an estimated cost, from what each provider call reported. */
function UsageSection() {
  const [days, setDays] = useState(30)
  const q = useQuery({ queryKey: ['ai-usage', days], queryFn: () => ok(api.GET('/ai/usage', { params: { query: { days } } })) })
  return (
    <section id="ai-usage" className="space-y-4 rounded-card border bg-card p-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="text-base font-semibold">Usage and cost</h2>
        <OptionSelect label="Period" value={String(days)} onChange={(v) => setDays(Number(v))} options={[{ value: '7', label: 'Last 7 days' }, { value: '30', label: 'Last 30 days' }, { value: '90', label: 'Last 90 days' }, { value: '365', label: 'Last year' }]} />
      </div>
      {q.error && <ErrorState error={q.error} onRetry={() => q.refetch()} />}
      {q.isPending && <TableSkeleton rows={3} cols={4} />}
      {q.data && (q.data.totals.calls === 0
        ? <p className="text-sm text-muted-foreground">No AI use in this period yet. Tokens are counted from the next question on.</p>
        : <>
          <dl className="grid gap-4 sm:grid-cols-4">
            {([['Questions', n(q.data.requests)], ['Model calls', n(q.data.totals.calls)], ['Input tokens', n(q.data.totals.input_tokens)], ['Output tokens', n(q.data.totals.output_tokens)]] as const).map(([k, v]) => (
              <div key={k}><dt className="text-sm text-muted-foreground">{k}</dt><dd className="text-xl font-medium tabular-nums">{v}</dd></div>
            ))}
          </dl>
          {q.data.prices_set
            ? <p className="text-sm">Estimated cost: <strong className="tabular-nums">{q.data.totals.cost}</strong> <span className="text-muted-foreground">in the currency of the prices you entered; the provider's own bill is the truth.</span></p>
            : <p className="text-sm text-muted-foreground">Add the prices per million tokens under Limits to see an estimated cost.</p>}
          <UsageTable title="By day" rows={q.data.by_day} cost={q.data.prices_set} />
          <UsageTable title="By person" rows={q.data.by_person} cost={q.data.prices_set} />
          <UsageTable title="By model" rows={q.data.by_model} cost={q.data.prices_set} />
        </>)}
    </section>
  )
}

export default function AiSettings() {
  const q = useQuery({ queryKey: ['ai-settings'], queryFn: () => ok(api.GET('/ai/settings')) })
  const [example, setExample] = useState(0) // each use of the guide's example starts the form again from the example values
  return (
    <div className="space-y-6">
      <PageHeader title="AI assistant" description="An optional assistant that answers questions from the records each person can already see. It never changes data." />
      <GuidePanel topic={guide} onUseExample={() => setExample(example + 1)} />
      {q.error && <ErrorState error={q.error} onRetry={() => q.refetch()} />}
      {q.isPending && <TableSkeleton rows={4} cols={2} />}
      {q.data && <Form key={example} settings={q.data} example={example > 0} />}
      {q.data && <UsageSection />}
    </div>
  )
}
