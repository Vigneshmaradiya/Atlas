import { useQuery } from '@tanstack/react-query'
import { Link } from 'react-router'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import type { components } from '@/api/schema'
import { useMe } from '@/shell/me'
import { ReportTile } from './PinnedReports'

/** The dashboard this person set as their Home dashboard, as a grid of tiles. Renders nothing when there is none. */
export function HomeDashboard() {
  const { can } = useMe()
  const q = useQuery({ queryKey: ['home-dashboard'], enabled: can('report.read'), staleTime: 30_000, queryFn: () => ok(api.GET('/dashboards/home')) })
  const d = q.data as components['schemas']['DashboardDetail'] | null | undefined
  if (!d) return null
  return (
    <section aria-label={`Dashboard ${d.dashboard.name}`} className="space-y-2">
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-sm font-semibold">{d.dashboard.name}</h2>
        <Link to={`/dashboards?d=${d.dashboard.id}`} className="text-sm text-muted-foreground hover:text-foreground">Open dashboard</Link>
      </div>
      {d.tiles.length === 0
        ? <p className="text-sm text-muted-foreground">This dashboard has no tiles yet.</p>
        : <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">{d.tiles.map((t) => <ReportTile key={t.report_id} id={t.report_id} name={t.name} definition={t.definition as components['schemas']['ReportRequest']} chartType={t.chart_type} />)}</div>}
    </section>
  )
}
