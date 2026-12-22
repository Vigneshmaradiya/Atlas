import type { components } from '@/api/schema'

type Kpi = components['schemas']['Kpi']

/**
 * Percent change as a trend. `inverse`: a rise is bad news. No previous figure (missing or zero) means no honest percent, so
 * there is no trend at all: the tile shows the figure alone rather than "New" or an invented number.
 */
export function trend(k: Kpi, inverse = false) {
  if (k.previous == null) return undefined
  const [v, p] = [Number(k.value), Number(k.previous)]
  if (!Number.isFinite(v) || !Number.isFinite(p) || p === 0) return undefined
  const direction = v === p ? 'flat' : v > p ? 'up' : 'down'
  const value = v === p ? 'No change' : `${v > p ? '+' : '-'}${(Math.abs((v - p) / p) * 100).toFixed(1)}%`
  return { value, direction, inverse, note: 'vs previous 30 days' } as const
}
