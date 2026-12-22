import type { components } from '@/api/schema'

type Kpi = components['schemas']['Kpi']

/** Percent change as a trend. `inverse`: a rise is bad news. No previous figure to divide by: say so instead of inventing a percent. */
export function trend(k: Kpi, inverse = false) {
  const [v, p] = [Number(k.value), Number(k.previous)]
  const direction = v === p ? 'flat' : v > p ? 'up' : 'down'
  const value = p === 0 ? (v === 0 ? 'No change' : 'New') : `${v > p ? '+' : '-'}${(Math.abs((v - p) / p) * 100).toFixed(1)}%`
  return { value, direction, inverse, note: 'vs previous 30 days' } as const
}
