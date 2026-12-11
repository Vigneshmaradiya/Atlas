import type { Datum } from '@/components/charts'
import type { components } from '@/api/schema'

export type ReportResult = components['schemas']['ReportResult']
export type ChartType = 'table' | 'bar' | 'line' | 'donut'
export const CHART_TYPES: { value: ChartType; label: string }[] = [
  { value: 'table', label: 'Table only' }, { value: 'bar', label: 'Bar chart' }, { value: 'line', label: 'Line chart' }, { value: 'donut', label: 'Donut chart' },
]

const TONES = ['primary', 'success', 'warning', 'muted', 'destructive'] as const
export const MAX_POINTS = 12

/** The first measure of each row, labelled by the dimensions joined with a slash. Empty when the result has no measure to draw. */
export function chartData(r: ReportResult): Datum[] {
  const dims = r.columns.filter((c) => c.kind === 'dimension').length
  if (dims === r.columns.length) return []
  return r.rows.slice(0, MAX_POINTS).map((row, i) => ({
    label: row.slice(0, dims).map((v) => v ?? '(none)').join(' / ') || 'Total',
    value: Number(row[dims]) || 0,
    tone: TONES[i % TONES.length],
  }))
}

