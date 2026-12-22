import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { ArrowUp, Check, ChevronDown, LayoutDashboard, Pin } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { Link } from 'react-router'
import { toast } from 'sonner'
import { done, ok } from '@/api/call'
import { api } from '@/api/client'
import { OptionSelect } from '@/components/controls'
import { Field, FormDialog } from '@/components/form'
import { MessageStrip } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { useMe } from '@/shell/me'
import { cn } from 'cn'
import type { ChartType } from '../reports/chart-data'
import { ReportView } from '../reports/ReportView'
import { askStore, CANNED, describeStep, reportOf, SOURCES, useRequested, useTurns, type Catalogue, type Step, type Turn } from './ask'

/** The conversation, shared by the full screen and the side drawer. */
export function AskPanel({ variant }: { variant: 'page' | 'drawer' }) {
  const { me, can } = useMe()
  const qc = useQueryClient()
  const turns = useTurns()
  const [question, setQuestion] = useState('')
  const [sources, setSources] = useState<string[]>([])
  const [pinning, setPinning] = useState<Turn | undefined>()
  const end = useRef<HTMLDivElement>(null)
  useEffect(() => { if (me) askStore.bind(me.user_id) }, [me])
  useEffect(() => { if (turns.length) end.current?.scrollIntoView({ block: 'nearest', behavior: 'smooth' }) }, [turns.length])

  const status = useQuery({ queryKey: ['ai-status'], enabled: can('ai.use'), queryFn: () => ok(api.GET('/ai/status')) })
  const catalogue = useQuery({ queryKey: ['report-datasets'], enabled: can('report.read'), queryFn: () => ok(api.GET('/reports/datasets')), staleTime: 60_000 })
  const modelOn = can('ai.use') && !!status.data?.available
  const canned = CANNED.flatMap((c) => { const e = catalogue.data?.examples.find((x) => x.name === c.example); return e ? [{ ...c, example: e }] : [] })

  const ask = async (text: string) => {
    const q = text.trim()
    if (!q || turns.some((t) => t.status === 'pending')) return
    const id = crypto.randomUUID()
    askStore.add({ id, question: q, mode: 'model', status: 'pending', steps: [] })
    setQuestion('')
    try {
      const a = await ok(api.POST('/ai/ask', { body: { question: q, sources } }))
      const steps: Step[] = a.tool_calls.map((c) => ({ tool: c.tool, arguments: (c.arguments ?? {}) as Record<string, unknown>, ok: c.ok, error: c.error }))
      askStore.patch(id, { status: 'done', answer: a.answer, steps, report: reportOf(steps) })
    } catch (e) {
      askStore.patch(id, { status: 'error', answer: (e as Error).message })
    }
  }
  /** A canned question: runs the prebuilt report as it is, no model involved. */
  const example = (c: (typeof canned)[number]) => {
    const e = c.example
    const steps: Step[] = [{ tool: 'run_report', arguments: e.definition as unknown as Record<string, unknown>, ok: true }]
    askStore.add({ id: crypto.randomUUID(), question: c.question, mode: 'rules', status: 'done', steps, answer: `This is a rule-based example, the report "${e.name}". It ran on your data without an AI model.`, report: { definition: e.definition, chart: e.chart_type as ChartType } })
  }

  const requested = useRequested()
  useEffect(() => { if (requested && modelOn) { const q = askStore.take(); if (q) void ask(q) } })

  /** Saves the answer's report once; later actions on the same answer reuse it. */
  const saveReport = async (t: Turn, name: string) => {
    if (t.savedId) return t.savedId
    const r = t.report
    if (!r) throw new Error('Nothing to save')
    const saved = await ok(api.POST('/saved-reports', { body: { name, definition: { ...r.definition, limit: Math.min(r.definition.limit ?? 12, 12) }, chart_type: r.chart, shared: false } }))
    askStore.patch(t.id, { savedId: saved.id })
    return saved.id
  }
  const refresh = () => { void qc.invalidateQueries({ queryKey: ['pinned-reports'] }); void qc.invalidateQueries({ queryKey: ['saved-reports'] }); void qc.invalidateQueries({ queryKey: ['dashboards'] }); void qc.invalidateQueries({ queryKey: ['dashboard'] }); void qc.invalidateQueries({ queryKey: ['home-dashboard'] }) }
  const pin = useMutation({
    mutationFn: async (name: string) => {
      if (!pinning) throw new Error('Nothing to pin')
      await done(api.PUT('/saved-reports/{id}/pin', { params: { path: { id: await saveReport(pinning, name) } } }))
    },
    onSuccess: () => { if (pinning) askStore.patch(pinning.id, { pinned: true }); setPinning(undefined); toast.success('Pinned to Home'); refresh() },
  })
  const [adding, setAdding] = useState<Turn | undefined>()
  const [target, setTarget] = useState('')
  const [dashName, setDashName] = useState('')
  const dashboards = useQuery({ queryKey: ['dashboards'], enabled: !!adding, queryFn: () => ok(api.GET('/dashboards')) })
  const mine = (dashboards.data ?? []).filter((d) => d.mine)
  const addTile = useMutation({
    mutationFn: async () => {
      if (!adding) throw new Error('Nothing to add')
      const reportId = await saveReport(adding, pinName.trim())
      return target ? ok(api.POST('/dashboards/{id}/tiles', { params: { path: { id: target } }, body: { report_id: reportId } })) : ok(api.POST('/dashboards', { body: { name: dashName.trim(), shared_role_id: null, report_ids: [reportId] } }))
    },
    onSuccess: (d) => { if (adding) askStore.patch(adding.id, { dashboard: d.dashboard.name }); setAdding(undefined); toast.success(`Added to ${d.dashboard.name}`); refresh() },
  })
  const [pinName, setPinName] = useState('')

  const busy = turns.some((t) => t.status === 'pending')
  const drawer = variant === 'drawer'
  return (
    <div className={cn('flex min-h-0 flex-col gap-4', drawer ? 'h-full overflow-y-auto pr-1' : 'w-full max-w-3xl')}>
      {!modelOn && (
        <MessageStrip tone="info" title="Free-form questions need an AI model">
          {can('ai.settings')
            ? <>Switch one on under <Link to="/ai" className="font-medium underline">Administration, AI assistant</Link> (an Anthropic key or a model you run). </>
            : 'Ask an administrator to switch on the AI assistant. '}
          Until then, the example questions below run ready-made reports without any model.
        </MessageStrip>
      )}
      <div className="space-y-4" aria-live="polite">
        {turns.length === 0 && modelOn && <p className="text-sm text-muted-foreground">Ask about purchasing, sales, stock or finance. Atlas runs your own reports to answer, shows each step, and never changes anything.{can('glossary.read') && <> It also reads your <Link to="/glossary" className="underline">company glossary</Link>.</>}</p>}
        {turns.map((t) => <AnswerCard key={t.id} turn={t} cat={catalogue.data} full={!drawer} onPin={can('report.write') && t.report && !t.pinned ? () => { setPinName(t.question.slice(0, 80)); setPinning(t) } : undefined}
          onAdd={can('report.write') && t.report && !t.dashboard ? () => { setPinName(t.question.slice(0, 80)); setDashName(t.question.slice(0, 80)); setTarget(''); setAdding(t) } : undefined} />)}
        <div ref={end} />
      </div>
      <div className="space-y-3">
        {(canned.length > 0 && (turns.length === 0 || !modelOn)) && (
          <div className="space-y-2">
            <h2 className="text-sm font-medium">{modelOn ? 'Examples' : 'Example questions, rule-based'}</h2>
            <ul className="flex flex-wrap gap-2">
              {canned.map((c) => (
                <li key={c.question}><Button variant="outline" size="sm" className="h-auto min-h-(--control-sm) whitespace-normal py-1.5 text-left" onClick={() => (modelOn ? void ask(c.question) : example(c))}>{c.question}</Button></li>
              ))}
            </ul>
          </div>
        )}
        <Composer value={question} onChange={setQuestion} onSend={() => void ask(question)} sources={sources} onSources={setSources} disabled={!modelOn} busy={busy} />
      </div>
      <FormDialog title="Pin to Home" description="Saves this answer's report and shows it on your Home. You can unpin it from Reports." open={!!pinning} onOpenChange={(o) => { if (!o) setPinning(undefined) }}
        onSubmit={() => pin.mutate(pinName.trim())} pending={pin.isPending} error={pin.error} submitLabel="Pin to Home">
        <Field label="Name" htmlFor="pin-name"><Input id="pin-name" required maxLength={80} value={pinName} onChange={(e) => setPinName(e.target.value)} /></Field>
      </FormDialog>
      <FormDialog title="Add to dashboard" description="Saves this answer's report and adds it as a tile. Tiles run as whoever opens the dashboard." open={!!adding} onOpenChange={(o) => { if (!o) setAdding(undefined) }}
        onSubmit={() => addTile.mutate()} pending={addTile.isPending} error={addTile.error} submitLabel="Add to dashboard">
        {!adding?.savedId && <Field label="Report name" htmlFor="dash-report"><Input id="dash-report" required maxLength={80} value={pinName} onChange={(e) => setPinName(e.target.value)} /></Field>}
        <Field label="Dashboard"><OptionSelect label="Dashboard" value={target} onChange={setTarget} className="w-full" options={[{ value: '', label: 'A new dashboard' }, ...mine.map((d) => ({ value: d.id, label: d.name }))]} /></Field>
        {!target && <Field label="New dashboard name" htmlFor="dash-name"><Input id="dash-name" required maxLength={80} value={dashName} onChange={(e) => setDashName(e.target.value)} /></Field>}
      </FormDialog>
    </div>
  )
}

/** The dark composer card: the question, the data sources it may use, and send (Enter). */
function Composer({ value, onChange, onSend, sources, onSources, disabled, busy }: { value: string; onChange: (v: string) => void; onSend: () => void; sources: string[]; onSources: (s: string[]) => void; disabled: boolean; busy: boolean }) {
  return (
    <form className="rounded-panel bg-(--tile-ink) p-4 text-white shadow-float ring-1 ring-white/20" onSubmit={(e) => { e.preventDefault(); onSend() }}>
      <label htmlFor="ask-question" className="sr-only">Your question</label>
      <textarea id="ask-question" rows={2} maxLength={2000} value={value} disabled={disabled} onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); onSend() } }}
        placeholder={disabled ? 'Free-form questions need an AI model' : 'Ask about suppliers, customers, stock or accounts'}
        className="block w-full resize-none bg-transparent text-base text-white outline-none placeholder:text-white/65 disabled:cursor-not-allowed" />
      <div className="mt-3 flex items-center justify-between gap-3">
        <div role="group" aria-label="Data sources" className="flex min-w-0 flex-wrap gap-2">
          {SOURCES.map((s) => {
            const on = sources.includes(s.id)
            return (
              <button key={s.id} type="button" aria-pressed={on} disabled={disabled} onClick={() => onSources(on ? sources.filter((x) => x !== s.id) : [...sources, s.id])}
                className={cn('h-8 rounded-pill border px-3 text-xs font-medium outline-none transition-colors focus-visible:ring-2 focus-visible:ring-white disabled:opacity-60', on ? 'border-white bg-white text-(--tile-ink)' : 'border-white/30 text-white hover:bg-white/10')}>{s.label}</button>
            )
          })}
        </div>
        <button type="submit" aria-label="Send question" disabled={disabled || busy || !value.trim()}
          className="grid size-10 shrink-0 place-items-center rounded-full bg-white text-(--tile-ink) outline-none focus-visible:ring-2 focus-visible:ring-white focus-visible:ring-offset-2 focus-visible:ring-offset-(--tile-ink) disabled:opacity-50"><ArrowUp className="size-5" aria-hidden /></button>
      </div>
    </form>
  )
}

function AnswerCard({ turn: t, cat, full, onPin, onAdd }: { turn: Turn; cat?: Catalogue; full: boolean; onPin?: () => void; onAdd?: () => void }) {
  const [open, setOpen] = useState(false)
  const n = t.steps.length
  return (
    <article aria-label={`Answer to: ${t.question}`} className="space-y-3">
      <p className="ml-auto w-fit max-w-[90%] rounded-card bg-muted px-4 py-2 text-sm">{t.question}</p>
      <div className="space-y-3 rounded-card bg-card p-4 shadow-soft ring-1 ring-border/70">
        {t.status === 'pending' ? (
          <div role="status" aria-label="Atlas is working"><Skeleton className="h-4 w-2/3" /><Skeleton className="mt-2 h-24 w-full" /></div>
        ) : t.status === 'error' ? (
          <MessageStrip tone="error">{t.answer}</MessageStrip>
        ) : (
          <>
            {/* Plain text only: model output is never rendered as HTML or links. */}
            <p className="whitespace-pre-wrap text-sm">{t.answer}</p>
            {n > 0 && (
              <div>
                <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="flex items-center gap-1 rounded-pill text-sm text-muted-foreground outline-offset-4 hover:text-foreground">
                  Reasoning, {n} {n === 1 ? 'step' : 'steps'}<ChevronDown className={cn('size-4 transition-transform', open && 'rotate-180')} aria-hidden />
                </button>
                {open && (
                  <ol className="mt-2 list-decimal space-y-1 pl-5 text-sm text-muted-foreground">
                    {t.steps.map((s, i) => <li key={i}>{describeStep(s, cat)}{!s.ok && <span className="text-destructive"> (refused{s.error ? `: ${s.error}` : ''})</span>}</li>)}
                  </ol>
                )}
              </div>
            )}
            {t.report && <AnswerReport report={t.report} full={full} />}
            {t.report && (
              <div className="flex flex-wrap items-center gap-2">
                {t.pinned ? <p className="flex items-center gap-1 text-sm text-success"><Check className="size-4" aria-hidden />Pinned to Home</p>
                  : onPin && <Button variant="outline" size="sm" onClick={onPin}><Pin className="size-4" aria-hidden />Pin to Home</Button>}
                {t.dashboard ? <p className="flex items-center gap-1 text-sm text-success"><Check className="size-4" aria-hidden />On dashboard {t.dashboard}</p>
                  : onAdd && <Button variant="outline" size="sm" onClick={onAdd}><LayoutDashboard className="size-4" aria-hidden />Add to dashboard</Button>}
              </div>
            )}
            {t.mode === 'model' && <p className="text-xs text-muted-foreground">AI answers can be wrong. Check the steps and figures before relying on them.</p>}
          </>
        )}
      </div>
    </article>
  )
}

/** The answer's report, run again as the signed-in person (never from a stored result), as a chart and, on the full screen, a table. */
function AnswerReport({ report, full }: { report: NonNullable<Turn['report']>; full: boolean }) {
  const q = useQuery({ queryKey: ['ask-report', report.definition], staleTime: 60_000, retry: false, queryFn: () => ok(api.POST('/reports/run', { body: report.definition })) })
  if (q.isPending) return <Skeleton className="h-24 w-full" />
  if (q.error) return <MessageStrip tone="error">The report behind this answer cannot be shown: {q.error.message}</MessageStrip>
  if (q.data.rows.length === 0) return <p className="py-4 text-center text-sm text-muted-foreground">No rows match.</p>
  return <ReportView result={q.data} chart={report.chart} compact={!full && report.chart !== 'table'} narrow={!full} />
}
