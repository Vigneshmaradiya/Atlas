import { ArrowDown, ArrowRight, ArrowUp, ArrowUpRight } from 'lucide-react'
import type { ReactNode } from 'react'
import { Link } from 'react-router'
import { useReducedMotion } from 'motion/react'
import { BorderBeam } from '@/components/magicui/border-beam'
import { cn } from '@/lib/utils'

export type Trend = { value: string; direction: 'up' | 'down' | 'flat'; /** What it is compared with, for example "vs last week". */ note?: string; /** A rise is bad news (expenses, amounts owed): the colours swap, the arrow does not. */ inverse?: boolean }

const TILE = {
  white: 'bg-card text-card-foreground ring-1 ring-border/70',
  yellow: 'bg-(image:--tile-yellow) text-(--tile-ink)',
  pink: 'bg-(image:--tile-pink) text-(--tile-ink)',
  blue: 'bg-(image:--tile-blue) text-(--tile-ink)',
} as const

/** A number with its decimals lighter and smaller: "93,422" large, ".50" soft. Only a decimal point splits it; any other text is shown whole. */
export function BigNumber({ value, unit, className }: { value: string; unit?: string; className?: string }) {
  const m = /^(.*?)([.,]\d{1,4})$/.exec(value)
  const [whole, dec] = m && /\d/.test(m[1]) ? [m[1], m[2]] : [value, '']
  return (
    <span className={cn('font-display text-4xl leading-none font-semibold tracking-tight tabular-nums sm:text-[2.75rem]', className)}>
      {unit && <span className="mr-1 align-top text-xl font-medium opacity-70">{unit}</span>}
      {whole}
      {dec && <span className="text-[0.62em] font-medium opacity-70">{dec}</span>}
    </span>
  )
}

/** The small circular badge beside a figure: green and up, red and down, grey when flat. The word beside it carries the meaning, not only the colour. */
export function TrendBadge({ trend }: { trend: Trend }) {
  const Icon = trend.direction === 'up' ? ArrowUp : trend.direction === 'down' ? ArrowDown : ArrowRight
  const word = trend.direction === 'up' ? 'Up' : trend.direction === 'down' ? 'Down' : 'Unchanged'
  const tone = trend.direction === 'flat' ? 'flat' : (trend.direction === 'up') !== !!trend.inverse ? 'good' : 'bad'
  return (
    <span className="inline-flex flex-wrap items-center gap-x-1.5 gap-y-1">
      <span className={cn('inline-grid size-7 place-items-center rounded-full text-white dark:text-[#0b1a11]', tone === 'good' && 'bg-success', tone === 'bad' && 'bg-destructive', tone === 'flat' && 'bg-muted-foreground')}>
        <Icon className="size-4" aria-hidden />
      </span>
      <span className="sr-only">{word}</span>
      <span className={cn('rounded-pill px-2 py-0.5 text-xs font-semibold tabular-nums', tone === 'good' && 'bg-success-soft text-success', tone === 'bad' && 'bg-destructive-soft text-destructive', tone === 'flat' && 'bg-muted text-muted-foreground')}>{trend.value}</span>
      {trend.note && <span className="text-xs opacity-70">{trend.note}</span>}
    </span>
  )
}

/**
 * A key figure: a label, a big numeral with lighter decimals, and an optional trend. `white` is the everyday card; a gradient tone
 * (`yellow`, `pink`, `blue`) is for ONE hero number on a page, never a whole row. With `to` the whole tile is a link with a round arrow.
 */
export function KpiTile({ label, value, unit, trend, tone = 'white', to, children, className }: {
  label: string
  value: string
  unit?: string
  trend?: Trend
  tone?: keyof typeof TILE
  to?: string
  /** Extra content under the figure, such as a Sparkline. */
  children?: ReactNode
  className?: string
}) {
  const still = useReducedMotion()
  const body = (
    <>
      {tone !== 'white' && !still && <BorderBeam size={90} duration={8} colorFrom="var(--tile-ink)" colorTo="var(--ring)" />}
      <div className="flex items-start justify-between gap-3">
        <p className={cn('text-sm font-medium', tone === 'white' ? 'text-muted-foreground' : 'text-(--tile-ink)')}>{label}</p>
        {to && <span aria-hidden className={cn('grid size-9 shrink-0 place-items-center rounded-full transition-transform group-hover/kpi:-translate-y-0.5 group-hover/kpi:translate-x-0.5', tone === 'white' ? 'bg-muted text-foreground' : 'bg-white/55 text-(--tile-ink)')}><ArrowUpRight className="size-4" /></span>}
      </div>
      <BigNumber value={value} unit={unit} className="mt-3 block" />
      {trend && <div className="mt-4"><TrendBadge trend={trend} /></div>}
      {children && <div className="mt-4">{children}</div>}
    </>
  )
  const box = cn('group/kpi relative block min-w-0 rounded-card p-5 shadow-soft transition-[transform,box-shadow] duration-150 sm:p-6', TILE[tone], className)
  return to
    ? <Link to={to} className={cn(box, 'hover:-translate-y-0.5 hover:shadow-float')}>{body}</Link>
    : <div className={box}>{body}</div>
}
