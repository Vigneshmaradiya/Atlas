import { useSyncExternalStore } from 'react'
import type { components } from '@/api/schema'
import type { ChartType } from '../reports/chart-data'

export type Def = components['schemas']['ReportRequest']
export type Catalogue = components['schemas']['Catalogue']
export type Step = { tool: string; arguments: Record<string, unknown>; ok: boolean; error?: string | null }
export type Turn = {
  id: string
  question: string
  /** `model` answered by the AI provider; `rules` is a canned example that ran without a model. */
  mode: 'model' | 'rules'
  status: 'pending' | 'done' | 'error'
  answer?: string
  steps: Step[]
  /** The report behind the answer, for the chart and for Pin to Home. */
  report?: { definition: Def; chart: ChartType }
  pinned?: boolean
  /** The saved report made from this answer (by Pin to Home or Add to dashboard), so doing both never saves it twice. */
  savedId?: string
  dashboard?: string
}

/** The data-source chips; the server maps each to its datasets (apps/api/src/ai.rs SOURCES). */
export const SOURCES = [
  { id: 'purchasing', label: 'Purchasing' },
  { id: 'sales', label: 'Sales' },
  { id: 'stock', label: 'Stock' },
  { id: 'finance', label: 'Finance' },
]

/** Canned questions for an install without a model: each maps to a prebuilt report of the catalogue. */
export const CANNED: { question: string; example: string }[] = [
  { question: 'Which suppliers do we spend the most with?', example: 'PO spend by supplier' },
  { question: 'How does purchasing spend change month by month?', example: 'PO spend by month' },
  { question: 'Which customers have the most open sales orders?', example: 'Open sales orders by customer' },
  { question: 'Where has stock moved the most?', example: 'Stock movements by warehouse' },
  { question: 'What do customers owe us, by age?', example: 'Receivables aging buckets' },
  { question: 'What do we owe suppliers, by age?', example: 'Payables aging buckets' },
  { question: 'How are production orders doing?', example: 'Production orders by status' },
]

// The conversation lives outside React so the side drawer and the full screen share it. It belongs to one person: it is dropped when someone else signs in.
let owner = ''
let turns: Turn[] = []
let requested = ''
const listeners = new Set<() => void>()
const emit = () => listeners.forEach((l) => l())
export const askStore = {
  bind(user: string) { if (owner !== user) { owner = user; turns = []; emit() } },
  add(t: Turn) { turns = [...turns, t]; emit() },
  patch(id: string, p: Partial<Turn>) { turns = turns.map((t) => (t.id === id ? { ...t, ...p } : t)); emit() },
  clear() { turns = []; emit() },
  /** A question from elsewhere (Home's composer); the panel asks it once it is mounted. */
  request(q: string) { requested = q; emit() },
  take() { const q = requested; requested = ''; return q },
}
const subscribe = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l) } }
export const useTurns = () => useSyncExternalStore(subscribe, () => turns, () => turns)
export const useRequested = () => useSyncExternalStore(subscribe, () => requested, () => requested)

/** A line chart for anything over time, otherwise bars; a result without a grouping is a table. */
export function chartFor(d: Def): ChartType {
  if (!d.dimensions?.length) return 'table'
  return /month|date|week|day|period|year/.test(d.dimensions[0]) ? 'line' : 'bar'
}

/** The last report the model ran successfully, as the answer's chart. */
export function reportOf(steps: Step[]): Turn['report'] {
  const last = [...steps].reverse().find((s) => s.tool === 'run_report' && s.ok)
  if (!last) return undefined
  const a = last.arguments as Partial<Def>
  if (!a.dataset || !a.measures?.length) return undefined
  const definition: Def = { dataset: a.dataset, dimensions: a.dimensions ?? [], measures: a.measures, filters: a.filters ?? [], sort: a.sort ?? [], limit: a.limit }
  return { definition, chart: chartFor(definition) }
}

const OPS: Record<string, string> = { eq: 'is', in: 'is any of', gte: 'is on or after', lte: 'is on or before' }

/** One step in words: which report, dataset and filters were used. */
export function describeStep(s: Step, cat?: Catalogue): string {
  if (s.tool === 'list_datasets') return 'Looked up which datasets you may report on'
  if (s.tool === 'search') return `Searched records for “${String((s.arguments as { q?: string }).q ?? '')}”`
  if (s.tool === 'read_guide') return 'Read the user guide'
  if (s.tool !== 'run_report') return `Looked up ${s.tool.replaceAll('_', ' ')}`
  const a = s.arguments as Partial<Def>
  const ds = cat?.datasets.find((d) => d.key === a.dataset)
  const label = (list: { key: string; label: string }[] | undefined, key: string) => list?.find((x) => x.key === key)?.label ?? key
  const by = (a.dimensions ?? []).map((k) => label(ds?.dimensions, k))
  const totals = (a.measures ?? []).map((k) => label(ds?.measures, k))
  const filters = (a.filters ?? []).map((f) => `${label(ds?.filters, f.key)} ${OPS[f.op] ?? f.op} ${f.values.map((v) => v.replaceAll('_', ' ')).join(', ')}`)
  return `Ran a report on ${ds?.label ?? a.dataset}: ${totals.join(', ')}${by.length ? `, grouped by ${by.join(', ')}` : ''}${filters.length ? `; filters: ${filters.join('; ')}` : '; no filters'}`
}
