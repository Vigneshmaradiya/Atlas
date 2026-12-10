import { cn } from '@/lib/utils'

// Small, dependency-free charts. Colours come from the theme tokens so they follow light and dark.
export type Datum = { label: string; value: number; tone?: 'primary' | 'success' | 'warning' | 'destructive' | 'muted'; to?: string }
const FILL = { primary: 'bg-primary', success: 'bg-success', warning: 'bg-warning', destructive: 'bg-destructive', muted: 'bg-muted-foreground/40' } as const
const STROKE = { primary: 'stroke-primary', success: 'stroke-success', warning: 'stroke-warning', destructive: 'stroke-destructive', muted: 'stroke-muted-foreground/40' } as const

/** Horizontal bars with the value at the end; every bar is as long as its share of the largest. */
export function BarList({ data, format = String, className }: { data: Datum[]; format?: (n: number) => string; className?: string }) {
  const max = Math.max(1, ...data.map((d) => d.value))
  return (
    <ul className={cn('space-y-3', className)}>
      {data.map((d) => (
        <li key={d.label} className="grid grid-cols-[minmax(0,9rem)_1fr_auto] items-center gap-3 text-sm">
          <span className="truncate text-muted-foreground">{d.label}</span>
          <span className="h-2.5 overflow-hidden rounded-full bg-muted" role="presentation">
            <span className={cn('block h-full rounded-full', FILL[d.tone ?? 'primary'])} style={{ width: `${(d.value / max) * 100}%` }} />
          </span>
          <span className="w-16 text-right font-medium tabular-nums">{format(d.value)}</span>
        </li>
      ))}
    </ul>
  )
}

/** A ring split by share, with the total in the middle and a legend. The legend is the accessible reading of the ring. */
export function Donut({ data, total, caption }: { data: Datum[]; total: number; caption: string }) {
  const sum = data.reduce((s, d) => s + d.value, 0)
  const r = 42, c = 2 * Math.PI * r
  return (
    <div className="flex flex-wrap items-center gap-6">
      <svg viewBox="0 0 100 100" className="size-36 shrink-0 -rotate-90" role="img" aria-label={`${caption}: ${data.map((d) => `${d.label} ${d.value}`).join(', ')}`}>
        <circle cx="50" cy="50" r={r} fill="none" strokeWidth="12" className="stroke-muted" />
        {sum > 0 && data.filter((d) => d.value > 0).map((d, i, all) => {
          const len = (d.value / sum) * c
          const start = all.slice(0, i).reduce((t, x) => t + (x.value / sum) * c, 0)
          return <circle key={d.label} cx="50" cy="50" r={r} fill="none" strokeWidth="12" className={STROKE[d.tone ?? 'primary']} strokeDasharray={`${len} ${c - len}`} strokeDashoffset={-start} />
        })}
        <g className="rotate-90 origin-center fill-foreground" textAnchor="middle">
          <text x="50" y="52" fontSize="18" fontWeight="600">{total}</text>
          <text x="50" y="64" fontSize="7" className="fill-muted-foreground">{caption}</text>
        </g>
      </svg>
      <ul className="min-w-0 flex-1 space-y-1.5 text-sm">
        {data.map((d) => (
          <li key={d.label} className="flex items-center gap-2">
            <span className={cn('size-2.5 shrink-0 rounded-full', FILL[d.tone ?? 'primary'])} aria-hidden />
            <span className="min-w-0 flex-1 truncate text-muted-foreground">{d.label}</span>
            <span className="font-medium tabular-nums">{d.value}</span>
          </li>
        ))}
      </ul>
    </div>
  )
}

/** A line with a soft fill under it for a short series (for example per day); the first and last values are written out. */
export function Sparkline({ values, labels, caption, tone = 'primary' }: { values: number[]; labels?: [string, string]; caption: string; tone?: keyof typeof STROKE }) {
  const w = 240, h = 56, max = Math.max(1, ...values), min = Math.min(0, ...values)
  const x = (i: number) => (values.length < 2 ? w / 2 : (i / (values.length - 1)) * w)
  const y = (v: number) => h - 4 - ((v - min) / (max - min || 1)) * (h - 8)
  const line = values.map((v, i) => `${i ? 'L' : 'M'}${x(i).toFixed(1)},${y(v).toFixed(1)}`).join(' ')
  return (
    <figure className="space-y-1">
      <svg viewBox={`0 0 ${w} ${h}`} className="h-16 w-full" role="img" aria-label={`${caption}: from ${values[0] ?? 0} to ${values[values.length - 1] ?? 0}, highest ${max}`} preserveAspectRatio="none">
        {values.length > 0 && <path d={`${line} L${w},${h} L0,${h} Z`} className="fill-primary/10" />}
        {values.length > 0 && <path d={line} fill="none" strokeWidth="2" strokeLinejoin="round" strokeLinecap="round" className={STROKE[tone]} vectorEffect="non-scaling-stroke" />}
      </svg>
      {labels && <figcaption className="flex justify-between text-xs text-muted-foreground"><span>{labels[0]}</span><span>{labels[1]}</span></figcaption>}
    </figure>
  )
}

/** One stacked bar split into segments, with a legend row under it. */
export function StackedBar({ data, format = String }: { data: Datum[]; format?: (n: number) => string }) {
  const sum = data.reduce((s, d) => s + d.value, 0)
  return (
    <div className="space-y-3">
      <div className="flex h-3 overflow-hidden rounded-full bg-muted" role="img" aria-label={data.map((d) => `${d.label} ${format(d.value)}`).join(', ')}>
        {sum > 0 && data.map((d) => d.value > 0 && <span key={d.label} className={FILL[d.tone ?? 'primary']} style={{ width: `${(d.value / sum) * 100}%` }} />)}
      </div>
      <ul className="grid grid-cols-2 gap-x-4 gap-y-1.5 text-sm sm:grid-cols-4">
        {data.map((d) => (
          <li key={d.label} className="flex items-center gap-2"><span className={cn('size-2.5 shrink-0 rounded-full', FILL[d.tone ?? 'primary'])} aria-hidden /><span className="truncate text-muted-foreground">{d.label}</span><span className="ml-auto font-medium tabular-nums">{format(d.value)}</span></li>
        ))}
      </ul>
    </div>
  )
}
