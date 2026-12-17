import { useQuery } from '@tanstack/react-query'
import { Link } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { Skeleton } from '@/components/ui/skeleton'
import { useMe } from '@/shell/me'
import { ReportView } from './ReportView'
import type { ChartType } from './chart-data'

type Saved = components['schemas']['SavedReport']

/** One pinned report on Home: it runs when Home opens, as the signed-in person, so it shows only what they may read. */
function Tile({ r }: { r: Saved }) {
  const q = useQuery({
    queryKey: ['pinned-report-run', r.id, r.updated_at], staleTime: 60_000, retry: false,
    queryFn: () => ok(api.POST('/reports/run', { body: { ...(r.definition as components['schemas']['ReportRequest']), limit: 12 } })),
  })
  const chart = (['bar', 'line', 'donut'].includes(r.chart_type) ? r.chart_type : 'bar') as ChartType
  return (
    <section aria-label={r.name} className="overflow-hidden rounded-card bg-card shadow-soft ring-1 ring-border/70">
      <header className="flex min-h-12 items-center justify-between border-b px-4">
        <h3 className="truncate text-sm font-semibold">{r.name}</h3>
        <Link to="/reports" className="text-sm text-muted-foreground hover:text-foreground">Open</Link>
      </header>
      <div className="p-4">
        {q.isPending ? <Skeleton className="h-24 w-full" /> : q.error ? <p className="text-sm text-muted-foreground">This report cannot be shown: {q.error.message}</p> : q.data.rows.length === 0 ? <p className="py-4 text-center text-sm text-muted-foreground">No rows yet.</p> : <ReportView result={q.data} chart={chart === 'table' ? 'bar' : chart} compact />}
      </div>
    </section>
  )
}

/** The reports this person pinned, as tiles. Renders nothing when there are none. */
export function PinnedReports() {
  const { can } = useMe()
  const pinned = useQuery({
    queryKey: ['pinned-reports'], enabled: can('report.read'), staleTime: 30_000,
    queryFn: async () => (await ok(api.GET('/saved-reports'))).filter((r) => r.pinned),
  })
  if (!pinned.data?.length) return null
  return (
    <section aria-label="Pinned reports" className="space-y-2">
      <h2 className="text-sm font-semibold">Pinned reports</h2>
      <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">{pinned.data.map((r) => <Tile key={r.id} r={r} />)}</div>
    </section>
  )
}
