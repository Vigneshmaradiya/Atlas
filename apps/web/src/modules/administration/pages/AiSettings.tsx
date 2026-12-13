import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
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

type Settings = components['schemas']['Settings']
type Input = components['schemas']['SettingsInput']

const PROVIDERS = [
  { id: 'openai_compatible', label: 'OpenAI-compatible service' },
  { id: 'local', label: 'Local model on your network' },
  { id: 'anthropic', label: 'Anthropic' },
]

const toInput = (s: Settings): Input => ({
  enabled: s.enabled, provider: s.provider, base_url: s.base_url ?? '', model: s.model ?? '',
  api_key_env: s.api_key_env ?? '', monthly_request_cap: s.monthly_request_cap, allow_private_endpoint: s.allow_private_endpoint,
  max_tokens: s.max_tokens, user_hourly_limit: s.user_hourly_limit,
})

function Form({ settings, example }: { settings: Settings; example: boolean }) {
  const qc = useQueryClient()
  const [form, setForm] = useState<Input>(() => (example ? { ...toInput(settings), monthly_request_cap: 500, user_hourly_limit: 20, max_tokens: 1024 } : toInput(settings)))
  const set = <K extends keyof Input>(k: K, v: Input[K]) => setForm((f) => ({ ...f, [k]: v }))
  const save = useMutation({
    mutationFn: () => ok(api.PUT('/ai/settings', { body: form })),
    onSuccess: (s) => {
      qc.setQueryData(['ai-settings'], s)
      setForm(toInput(s))
      toast.success(s.enabled ? 'AI is on for your organisation' : 'AI is off')
      return qc.invalidateQueries({ queryKey: ['ai-status'] })
    },
  })
  return (
    <form className="max-w-2xl space-y-5" onSubmit={(e) => { e.preventDefault(); save.mutate() }}>
      <MessageStrip tone="info">
        When AI is on, the question a person types and the records the assistant reads to answer it (only what that person may already see)
        are sent to the provider you choose below. Atlas sends nothing else and has no telemetry. Atlas does not train on your data;
        what the provider does with it is set by your agreement with them, so use a local model if the data must not leave your network.
        AI is optional, is off by default, cannot change anything, and every request is recorded in the audit log.
      </MessageStrip>
      <label className="flex items-center gap-3 text-sm font-medium">
        <input type="checkbox" role="switch" className="size-4" checked={form.enabled} onChange={(e) => set('enabled', e.target.checked)} />
        Turn on AI for this organisation
        <Badge variant={settings.enabled ? 'success' : 'neutral'}>{settings.enabled ? 'On' : 'Off'}</Badge>
      </label>
      <Field label="Provider" htmlFor="ai-provider">
        <select id="ai-provider" className="h-9 w-full rounded-md border bg-background px-2 text-sm" value={form.provider} onChange={(e) => set('provider', e.target.value)}>
          {PROVIDERS.map((p) => <option key={p.id} value={p.id}>{p.label}</option>)}
        </select>
      </Field>
      <Field label="Endpoint" htmlFor="ai-url" hint="The base address of an OpenAI-compatible chat API, for example https://api.example.com/v1. For Anthropic, leave empty to use https://api.anthropic.com.">
        <Input id="ai-url" value={form.base_url ?? ''} onChange={(e) => set('base_url', e.target.value)} placeholder="https://" />
      </Field>
      <Field label="Model" htmlFor="ai-model">
        <Input id="ai-model" value={form.model ?? ''} onChange={(e) => set('model', e.target.value)} />
      </Field>
      <Field label="Key variable" htmlFor="ai-key"
        hint={<>Atlas never stores the key. Set it in the server environment and enter its name here (it must start with ATLAS_AI_KEY_). {settings.api_key_env && (settings.api_key_set ? 'The server can read it.' : 'The server cannot read it yet.')}</>}>
        <Input id="ai-key" value={form.api_key_env ?? ''} onChange={(e) => set('api_key_env', e.target.value)} placeholder="ATLAS_AI_KEY_MAIN" />
      </Field>
      <Field label="Requests per month" htmlFor="ai-cap" hint={`Used so far this month: ${settings.used_this_month}.`}>
        <Input id="ai-cap" type="number" min={1} max={1000000} value={form.monthly_request_cap} onChange={(e) => set('monthly_request_cap', Number(e.target.value))} />
      </Field>
      <Field label="Requests per user per hour" htmlFor="ai-hourly">
        <Input id="ai-hourly" type="number" min={1} max={10000} value={form.user_hourly_limit} onChange={(e) => set('user_hourly_limit', Number(e.target.value))} />
      </Field>
      <Field label="Answer length limit (tokens)" htmlFor="ai-tokens" hint="The most the model may write per step, 64 to 8192.">
        <Input id="ai-tokens" type="number" min={64} max={8192} value={form.max_tokens} onChange={(e) => set('max_tokens', Number(e.target.value))} />
      </Field>
      <label className="flex items-center gap-3 text-sm">
        <input type="checkbox" className="size-4" checked={form.allow_private_endpoint} onChange={(e) => set('allow_private_endpoint', e.target.checked)} />
        Allow a private-network or plain http address (for a local model)
      </label>
      {save.error && <MessageStrip tone="error">{save.error.message}</MessageStrip>}
      <Button type="submit" disabled={save.isPending}>Save</Button>
    </form>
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
    </div>
  )
}
