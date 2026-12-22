import { useEffect, useId, useRef, useState } from 'react'
import { cn } from '@/lib/utils'

// Small, dependency-free SVG charts. Colours come from the theme tokens so they follow light and dark. Every chart has a text reading
// (a legend, a caption or a hidden table) so nothing depends on colour or on seeing the picture.
export type Datum = { label: string; value: number; tone?: 'primary' | 'success' | 'warning' | 'destructive' | 'muted'; to?: string }
const FILL = { primary: 'bg-chart-1', success: 'bg-chart-2', warning: 'bg-chart-3', destructive: 'bg-chart-4', muted: 'bg-chart-5/50' } as const
const STROKE = { primary: 'stroke-chart-1', success: 'stroke-chart-2', warning: 'stroke-chart-3', destructive: 'stroke-chart-4', muted: 'stroke-chart-5/50' } as const

/** Horizontal bars with the value at the end; every bar is as long as its share of the largest. */
export function BarList({ data, format = (n) => n.toLocaleString('en-IN', { maximumFractionDigits: 2 }), className, narrow }: { data: Datum[]; format?: (n: number) => string; className?: string; /** For a column about 20rem wide (a drawer): narrower label and value columns so the bars stay readable. */ narrow?: boolean }) {
  const max = Math.max(1, ...data.map((d) => d.value))
  return (
    <ul className={cn('@container space-y-3', className)}>
      {data.map((d) => (
        <li key={d.label} className={cn('grid items-center gap-3 text-sm', narrow ? 'grid-cols-[minmax(0,6rem)_minmax(0,1fr)_5.5rem]' : 'grid-cols-[minmax(0,6rem)_minmax(0,1fr)_5.5rem] @lg:grid-cols-[minmax(0,10rem)_minmax(0,1fr)_7.5rem]')}>
          <span className="truncate text-muted-foreground">{d.label}</span>
          <span className="h-2.5 overflow-hidden rounded-full bg-muted" role="presentation">
            <span className={cn('block h-full rounded-full', FILL[d.tone ?? 'primary'])} style={{ width: `${(d.value / max) * 100}%` }} />
          </span>
          <span className="text-right font-semibold tabular-nums whitespace-nowrap">{format(d.value)}</span>
        </li>
      ))}
    </ul>
  )
}

/**
 * A ring split by share with the total in the middle. The callouts (a pill per slice with its colour, name and value) are the
 * labels and the accessible reading of the ring.
 */
/** Short form for the donut hole (8.6 Cr), so a long total never spills over the ring. */
const compact = (n: number) => n.toLocaleString('en-IN', { notation: 'compact', maximumFractionDigits: 1 })

// Slice colours come from the theme tokens, so they follow light and dark. "categories": distinct but muted hues (unordered
// things such as statuses). "ordered": graded shades of the one accent, weakest first (aging buckets, ranks), so a chart keeps one accent.
const CATEGORY = ['var(--chart-1)', 'var(--chart-2)', 'var(--chart-3)', 'var(--chart-4)', 'var(--chart-5)']
export type SliceMode = 'categories' | 'ordered'
export function sliceColor(i: number, n: number, mode: SliceMode = 'categories'): string {
  if (mode === 'ordered') return `color-mix(in oklch, var(--chart-1) ${n < 2 ? 100 : Math.round(42 + (58 * i) / (n - 1))}%, var(--card))`
  return i < CATEGORY.length ? `color-mix(in oklch, ${CATEGORY[i]} 78%, var(--card))` : `color-mix(in oklch, var(--foreground) ${Math.max(15, 45 - 8 * (i - CATEGORY.length))}%, var(--card))`
}

export function Donut({ data, total, caption, mode = 'categories' }: { data: Datum[]; total: number; caption: string; mode?: SliceMode }) {
  const sum = data.reduce((s, d) => s + d.value, 0)
  const r = 40, c = 2 * Math.PI * r
  const [active, setActive] = useState<string | null>(null) // hover or focus on a slice or its pill
  const on = data.find((d) => d.label === active)
  const pct = (d: Datum) => (sum > 0 ? `${((d.value / sum) * 100).toFixed(1)}%` : '')
  const hover = (label: string | null) => ({ onMouseEnter: () => setActive(label), onMouseLeave: () => setActive(null), onFocus: () => setActive(label), onBlur: () => setActive(null) })
  return (
    <div className="flex flex-col items-center gap-5">
      <svg viewBox="0 0 100 100" className="size-48 shrink-0 -rotate-90" role="img" aria-label={`${caption}: ${data.map((d) => `${d.label} ${d.value}`).join(', ')}`}>
        <circle cx="50" cy="50" r={r} fill="none" strokeWidth="11" className="stroke-muted" />
        {sum > 0 && data.map((d, i) => ({ d, i })).filter(({ d }) => d.value > 0).sort((a, b) => Number(a.d.label === active) - Number(b.d.label === active)).map(({ d, i }) => {
          const share = (x: Datum) => Math.max((x.value / sum) * c, 0.012 * c) // every slice stays at least 1.2% wide so a small one can still be hovered
          const len = Math.max(0.5, share(d) - 1.6) // a small gap between slices
          const start = data.slice(0, i).filter((x) => x.value > 0).reduce((t, x) => t + share(x), 0)
          return (
            <circle key={d.label} cx="50" cy="50" r={r} fill="none" strokeWidth={active === d.label ? 14 : 11} stroke={sliceColor(i, data.length, mode)} className={cn('cursor-pointer transition-opacity', active && active !== d.label && 'opacity-30')}
              strokeDasharray={`${len} ${c - len}`} strokeDashoffset={-start} {...hover(d.label)}>
              <title>{`${d.label}: ${d.value.toLocaleString('en-IN', { maximumFractionDigits: 2 })} (${pct(d)})`}</title>
            </circle>
          )
        })}
        <g className="rotate-90 origin-center fill-foreground" textAnchor="middle">
          <text x="50" y={on ? 49 : 53} fontSize="13" fontWeight="600">{compact(on ? on.value : total)}</text>
          <text x="50" y={on ? 59 : 65} fontSize="5.5" className="fill-muted-foreground">{on ? `${pct(on)} of ${caption}` : caption}</text>
          {on && <text x="50" y="67" fontSize="5.5">{on.label.length > 22 ? `${on.label.slice(0, 21)}…` : on.label}</text>}
        </g>
      </svg>
      <ul className="flex w-full min-w-0 flex-wrap justify-center gap-2 text-sm">
        {data.map((d) => (
          <li key={d.label} tabIndex={0} className={cn('inline-flex items-center gap-2 rounded-pill bg-muted py-1 pr-3 pl-2.5 outline-none transition-opacity focus-visible:ring-2 focus-visible:ring-ring', active && active !== d.label && 'opacity-40')} {...hover(d.label)}>
            <span className="size-2.5 shrink-0 rounded-full" style={{ background: sliceColor(data.indexOf(d), data.length, mode) }} aria-hidden />
            <span className="min-w-0 truncate text-muted-foreground">{d.label}</span>
            <span className="font-semibold tabular-nums">{d.value.toLocaleString('en-IN', { maximumFractionDigits: 2 })}</span>
          </li>
        ))}
      </ul>
    </div>
  )
}

/** A smooth path through points (Catmull-Rom turned into cubic curves), so the line reads as one calm stroke. */
function smooth(pts: [number, number][]) {
  if (pts.length < 2) return pts.length ? `M${pts[0][0]},${pts[0][1]}` : ''
  let d = `M${pts[0][0].toFixed(1)},${pts[0][1].toFixed(1)}`
  for (let i = 0; i < pts.length - 1; i++) {
    const p0 = pts[i - 1] ?? pts[i], p1 = pts[i], p2 = pts[i + 1], p3 = pts[i + 2] ?? p2
    // The control points stay between the two neighbouring values, so a curve never dips below a flat zero or above a peak.
    const lo = Math.min(p1[1], p2[1]), hi = Math.max(p1[1], p2[1])
    const c1 = [p1[0] + (p2[0] - p0[0]) / 6, Math.min(hi, Math.max(lo, p1[1] + (p2[1] - p0[1]) / 6))]
    const c2 = [p2[0] - (p3[0] - p1[0]) / 6, Math.min(hi, Math.max(lo, p2[1] - (p3[1] - p1[1]) / 6))]
    d += ` C${c1[0].toFixed(1)},${c1[1].toFixed(1)} ${c2[0].toFixed(1)},${c2[1].toFixed(1)} ${p2[0].toFixed(1)},${p2[1].toFixed(1)}`
  }
  return d
}

/** A line with a soft fill under it for a short series (for example per day); the first and last values are written out. */
export function Sparkline({ values, labels, caption, tone = 'primary' }: { values: number[]; labels?: [string, string]; caption: string; tone?: keyof typeof STROKE }) {
  const w = 240, h = 56, max = Math.max(1, ...values), min = Math.min(0, ...values)
  const x = (i: number) => (values.length < 2 ? w / 2 : (i / (values.length - 1)) * w)
  const y = (v: number) => h - 4 - ((v - min) / (max - min || 1)) * (h - 8)
  const line = smooth(values.map((v, i) => [x(i), y(v)]))
  return (
    <figure className="space-y-1">
      <svg viewBox={`0 0 ${w} ${h}`} className="h-16 w-full" role="img" aria-label={`${caption}: from ${values[0] ?? 0} to ${values[values.length - 1] ?? 0}, highest ${max}`} preserveAspectRatio="none">
        {values.length > 1 && <path d={`${line} L${w},${h} L0,${h} Z`} className="fill-chart-1/10" />}
        {values.length > 0 && <path d={line} fill="none" strokeWidth="2" strokeLinejoin="round" strokeLinecap="round" className={STROKE[tone]} vectorEffect="non-scaling-stroke" />}
      </svg>
      {labels && <figcaption className="flex justify-between text-xs text-muted-foreground"><span>{labels[0]}</span><span>{labels[1]}</span></figcaption>}
    </figure>
  )
}

export type LineSeries = { label: string; values: number[]; tone?: 'ink' | 'success' | 'primary' }
const LINE = { ink: 'stroke-foreground', success: 'stroke-chart-2', primary: 'stroke-chart-1' } as const
const DOT = { ink: 'fill-foreground', success: 'fill-chart-2', primary: 'fill-chart-1' } as const
const KEY = { ink: 'bg-foreground', success: 'bg-chart-2', primary: 'bg-chart-1' } as const

/**
 * A thin line chart with up to two series (for example last week and this week): a dashed grid, dot markers, and a value chip that
 * follows the pointer or the arrow keys. A hidden table repeats every number for screen readers.
 */
export function LineChart({ series, xLabels, caption, format = String, className }: { series: LineSeries[]; xLabels: string[]; caption: string; format?: (n: number) => string; className?: string }) {
  const id = useId()
  const [hover, setHover] = useState<number | null>(null)
  // The drawing is as wide as its box, so type stays a real 11px instead of shrinking with the card.
  const box = useRef<HTMLDivElement>(null)
  const [W, setW] = useState(560)
  useEffect(() => {
    const el = box.current
    if (!el) return
    const ro = new ResizeObserver(([e]) => setW(Math.max(240, Math.round(e.contentRect.width))))
    ro.observe(el)
    return () => ro.disconnect()
  }, [])
  const n = Math.max(1, ...series.map((s) => s.values.length))
  const all = series.flatMap((s) => s.values)
  const max = Math.max(1, ...all), min = Math.min(0, ...all)
  const H = 232, R = 12, T = 16, B = 40
  // Four evenly spaced ticks, rounded; when the range is small they collapse to whole numbers with no repeats.
  const ticks = [...new Set([0, 1, 2, 3].map((t) => Math.round(min + ((max - min) * t) / 3)))]
  const L = Math.max(40, 18 + 6.5 * Math.max(...ticks.map((t) => format(t).length))) // room for the longest tick label ("13.3Cr")
  const x = (i: number) => (n < 2 ? (L + W - R) / 2 : L + (i / (n - 1)) * (W - L - R))
  const y = (v: number) => T + (1 - (v - min) / (max - min || 1)) * (H - T - B)
  const at = (i: number) => Math.max(0, Math.min(n - 1, i))
  return (
    <figure className={cn('space-y-3', className)}>
      <div ref={box} className="relative">
        <svg viewBox={`0 0 ${W} ${H}`} width={W} height={H} className="block max-w-full touch-none outline-none focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring" role="img" tabIndex={0} aria-label={`${caption}. Use the arrow keys to read each point.`} aria-describedby={`${id}-t`}
          onPointerMove={(e) => { const r = e.currentTarget.getBoundingClientRect(); setHover(at(Math.round((((e.clientX - r.left) / r.width) * W - L) / ((W - L - R) / Math.max(1, n - 1))))) }}
          onPointerLeave={() => setHover(null)} onBlur={() => setHover(null)}
          onKeyDown={(e) => { if (e.key === 'ArrowRight') { e.preventDefault(); setHover((h) => at((h ?? -1) + 1)) } else if (e.key === 'ArrowLeft') { e.preventDefault(); setHover((h) => at((h ?? n) - 1)) } else if (e.key === 'Escape') setHover(null) }}>
          {ticks.map((t) => (
            <g key={t}>
              <line x1={L} x2={W - R} y1={y(t)} y2={y(t)} strokeDasharray="4 5" className="stroke-border" strokeWidth="1" />
              <text x={L - 10} y={y(t) + 4} textAnchor="end" fontSize="11" className="fill-muted-foreground tabular-nums">{format(t)}</text>
            </g>
          ))}
          {xLabels.map((l, i) => (i % Math.ceil(n / 8) === 0 ? <text key={l + i} x={x(i)} y={H - 10} textAnchor="middle" fontSize="11" className="fill-muted-foreground">{l}</text> : null))}
          {hover !== null && <line x1={x(hover)} x2={x(hover)} y1={T} y2={H - B} strokeDasharray="3 4" className="stroke-muted-foreground" strokeWidth="1" />}
          {series.map((s) => {
            const tone = s.tone ?? 'ink'
            return (
              <g key={s.label}>
                <path d={smooth(s.values.map((v, i) => [x(i), y(v)]))} fill="none" strokeWidth="2" strokeLinecap="round" className={LINE[tone]} />
                {s.values.map((v, i) => (hover === i || s.values.length <= 12) && <circle key={i} cx={x(i)} cy={y(v)} r={hover === i ? 5 : 3} className={cn(DOT[tone], 'stroke-card')} strokeWidth="2" />)}
              </g>
            )
          })}
        </svg>
        {hover !== null && (
          <div role="status" className="pointer-events-none absolute -translate-x-1/2 -translate-y-full rounded-pill bg-primary px-3 py-1 text-xs font-semibold whitespace-nowrap text-primary-foreground shadow-float"
            style={{ left: `${(x(hover) / W) * 100}%`, top: `${(Math.min(...series.map((s) => (s.values[hover] === undefined ? H : y(s.values[hover]))) ) / H) * 100}%`, marginTop: -8 }}>
            {xLabels[hover]}: {series.map((s) => `${format(s.values[hover] ?? 0)}`).join(' / ')}
          </div>
        )}
      </div>
      <figcaption className="flex flex-wrap items-center gap-x-5 gap-y-1 text-xs text-muted-foreground">
        {series.map((s) => <span key={s.label} className="inline-flex items-center gap-1.5"><span aria-hidden className={cn('size-2 rounded-full', KEY[s.tone ?? 'ink'])} />{s.label}</span>)}
      </figcaption>
      <table id={`${id}-t`} className="sr-only">
        <caption>{caption}</caption>
        <thead><tr><th scope="col">Point</th>{series.map((s) => <th key={s.label} scope="col">{s.label}</th>)}</tr></thead>
        <tbody>{Array.from({ length: n }, (_, i) => <tr key={i}><th scope="row">{xLabels[i] ?? i + 1}</th>{series.map((s) => <td key={s.label}>{format(s.values[i] ?? 0)}</td>)}</tr>)}</tbody>
      </table>
    </figure>
  )
}

/** One stacked bar split into segments, with a legend row under it. */
export function StackedBar({ data, format = String, mode }: { data: Datum[]; format?: (n: number) => string; /** `ordered`: graded shades of the one accent instead of each datum's tone. */ mode?: SliceMode }) {
  const paint = (d: Datum): { style?: React.CSSProperties; className?: string } => mode === 'ordered' ? { style: { background: sliceColor(data.indexOf(d), data.length, mode) } } : { className: FILL[d.tone ?? 'primary'] }
  const sum = data.reduce((s, d) => s + d.value, 0)
  return (
    <div className="space-y-3">
      <div className="flex h-3 gap-0.5 overflow-hidden rounded-full bg-muted" role="img" aria-label={data.map((d) => `${d.label} ${format(d.value)}`).join(', ')}>
        {sum > 0 && data.map((d) => d.value > 0 && <span key={d.label} {...paint(d)} style={{ ...paint(d).style, width: `${(d.value / sum) * 100}%` }} />)}
      </div>
      <ul className="grid grid-cols-2 gap-x-4 gap-y-1.5 text-sm sm:grid-cols-4">
        {data.map((d) => (
          <li key={d.label} className="flex items-center gap-2"><span {...paint(d)} className={cn('size-2.5 shrink-0 rounded-full', paint(d).className)} aria-hidden /><span className="truncate text-muted-foreground">{d.label}</span><span className="ml-auto font-semibold tabular-nums">{format(d.value)}</span></li>
        ))}
      </ul>
    </div>
  )
}
