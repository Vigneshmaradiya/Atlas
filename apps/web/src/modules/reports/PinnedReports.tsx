import { useQuery } from '@tanstack/react-query'
import { RefreshCw } from 'lucide-react'
import type { ReactNode } from 'react'
import { Link } from 'react-router'
import { cn } from 'cn'
import { Button } from '@/components/ui/button'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { Skeleton } from '@/components/ui/skeleton'
import { useMe } from '@/shell/me'
import { ReportView } from './ReportView'
import type { ChartType } from './chart-data'

type Saved = components['schemas']['SavedReport']

type TileProps = { id: string; name: string; definition: components['schemas']['ReportRequest']; chartType: string; version?: string; actions?: ReactNode }

/** One report tile: it runs when shown, as the signed-in person, so it shows only what they may read. Has loading, empty and error states and a refresh button. */
export function ReportTile({ id, name, definition, chartType, version, actions }: TileProps) {
  const q = useQuery({
    queryKey: ['pinned-report-run', id, version ?? '', definition], staleTime: 60_000, retry: false,
    queryFn: () => ok(api.POST('/reports/run', { body: { ...definition, limit: 12 } })),
  })
  const chart = (['bar', 'line', 'donut'].includes(chartType) ? chartType : 'bar') as ChartType
  return (
    <section aria-label={name} className="self-start overflow-hidden rounded-card bg-card shadow-soft ring-1 ring-border/70">
      <header className="flex min-h-12 items-center justify-between gap-2 border-b px-4">
        <h3 className="truncate text-sm font-semibold">{name}</h3>
        <div className="flex shrink-0 items-center gap-1">
          <Button variant="ghost" size="icon-sm" aria-label={`Refresh ${name}`} disabled={q.isFetching} onClick={() => void q.refetch()}><RefreshCw className={cn('size-4', q.isFetching && 'animate-spin')} aria-hidden /></Button>
          {actions}
          <Link to="/reports" className="px-1 text-sm text-muted-foreground hover:text-foreground">Open</Link>
        </div>
      </header>
      <div className="p-4">
        {q.isPending ? <Skeleton className="h-24 w-full" /> : q.error ? (
          <div role="alert" className="flex items-center justify-between gap-3 text-sm text-muted-foreground"><span>This tile cannot be shown: {q.error.message}</span><Button variant="outline" size="sm" onClick={() => void q.refetch()}>Try again</Button></div>
        ) : q.data.rows.length === 0 ? <p className="py-4 text-center text-sm text-muted-foreground">No rows yet.</p> : <ReportView result={q.data} chart={chart === 'table' ? 'bar' : chart} compact />}
      </div>
    </section>
  )
}

function Tile({ r }: { r: Saved }) {
  return <ReportTile id={r.id} name={r.name} definition={r.definition as components['schemas']['ReportRequest']} chartType={r.chart_type} version={r.updated_at} />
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
