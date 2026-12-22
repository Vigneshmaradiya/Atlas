import type { ReactNode } from 'react'

/** What a column holds. Decides alignment and formatting, so screens never style cells one by one. */
export type ColumnKind = 'text' | 'number' | 'amount' | 'money' | 'date' | 'datetime' | 'mono'

/**
 * A column described as data. Screens declare these; the grid renders them. Custom fields (ADR 0009) become more of
 * these, built at runtime from a tenant's field definitions, so they appear on every list without per-screen code.
 */
export type GridColumn<T> = {
  id: string
  header: string
  /** The value, as the API sent it. Money and quantities stay decimal strings. */
  value: (row: T) => string | number | null | undefined
  kind?: ColumnKind
  /** Currency code for `money` columns. */
  currency?: (row: T) => string
  /** Custom cell, for links and badges. Sorting still uses `value`. */
  render?: (row: T) => ReactNode
  sortable?: boolean
  defaultHidden?: boolean
}

export type SortState = { id: string; desc: boolean } | null
export type PageState = { offset: number; limit: number; total: number }
