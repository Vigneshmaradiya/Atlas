import { BarList, Donut, Sparkline } from '@/components/charts'
import { EmptyState } from '@/components/page'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { chartData, MAX_POINTS, type ChartType, type ReportResult } from './chart-data'

/** A report result as a chart (when asked for) and a table. `compact` drops the table, for Home tiles. */
export function ReportView({ result, chart, compact, narrow, loading, error, onRetry }: { result?: ReportResult; chart: ChartType; compact?: boolean; narrow?: boolean; loading?: boolean; error?: Error | null; onRetry?: () => void }) {
  const columns: GridColumn<(string | null)[]>[] = (result?.columns ?? []).map((c, i) => ({
    id: c.key, header: c.label, kind: c.kind === 'dimension' ? 'text' : 'number', sortable: true, value: (row) => row[i],
  }))
  const data = result ? chartData(result) : []
  const measure = result?.columns.find((c) => c.kind !== 'dimension')?.label ?? ''
  const total = data.reduce((t, d) => t + d.value, 0)
  const drawn = chart !== 'table' && data.length > 0
  return (
    <div className="space-y-4">
      {drawn && (
        <div className={compact ? '' : 'rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4'}>
          <p className="mb-3 text-xs text-muted-foreground">{measure}{result && result.rows.length > MAX_POINTS ? `, first ${MAX_POINTS} rows` : ''}</p>
          {chart === 'bar' && <BarList narrow={narrow} data={data.map(({ tone: _tone, ...d }) => d)} format={(n) => n.toLocaleString('en-IN', { maximumFractionDigits: 2 })} />}
          {chart === 'donut' && <Donut data={data} total={Math.round(total * 100) / 100} caption={measure} />}
          {chart === 'line' && <Sparkline values={data.map((d) => d.value)} labels={[data[0].label, data[data.length - 1].label]} caption={measure} />}
        </div>
      )}
      {!compact && (
        <DataGrid caption="Report result" columns={columns} rows={result?.rows} getRowId={(r) => r.join('|')} loading={loading} error={error} onRetry={onRetry} columnPicker={false}
          exportAll={result ? async () => ({ rows: result.rows, truncated: result.truncated }) : undefined}
          empty={<EmptyState title="No rows" hint="Nothing matches these filters." />} />
      )}
      {result?.truncated && <p role="status" className="text-sm text-warning">Only the first {result.rows.length} rows are shown. Add a filter or fewer dimensions to see the rest.</p>}
    </div>
  )
}
