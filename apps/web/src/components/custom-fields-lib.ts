import { useQuery } from '@tanstack/react-query'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import type { GridColumn } from '@/components/data-grid/types'

export type FieldDef = components['schemas']['FieldDef']
export type CustomEntity = 'supplier' | 'product' | 'purchase_order' | 'purchase_order_line'
/** What a form holds for each field while it is open: text as typed, a decimal as a string, a boolean as a boolean. */
export type CustomValues = Record<string, string | boolean>

export function useCustomFields(entity: CustomEntity) {
  return useQuery({ queryKey: ['custom-fields', entity], queryFn: () => ok(api.GET('/custom-fields', { params: { query: { entity } } })) })
}

/** What a form holds for a record's stored values, to start an edit from. */
export function valuesFrom(defs: FieldDef[] | undefined, extensions: unknown): CustomValues {
  const stored = (extensions ?? {}) as Record<string, unknown>
  const out: CustomValues = {}
  for (const d of defs ?? []) {
    const v = stored[d.key]
    if (typeof v === 'boolean' || typeof v === 'string') out[d.key] = v
  }
  return out
}

/**
 * The `extensions` a request sends: only what changed from `original` (nothing, when creating). A cleared value is `null`.
 * A boolean is sent only when the person touched it, or the field is required, so no record gets a "no" it never chose.
 * A decimal stays a string and is never converted to a number.
 */
export function extensionsBody(defs: FieldDef[] | undefined, values: CustomValues, original?: unknown): Record<string, string | boolean | null> {
  const before = (original ?? {}) as Record<string, unknown>
  const out: Record<string, string | boolean | null> = {}
  for (const d of defs ?? []) {
    if (!d.active) continue
    const v = values[d.key]
    const was = before[d.key]
    if (d.kind === 'boolean') {
      if (v !== undefined) { if (v !== was) out[d.key] = v as boolean }
      else if (d.required && was === undefined) out[d.key] = false
    } else if (typeof v === 'string' && v.trim()) {
      if (v.trim() !== was) out[d.key] = v.trim()
    } else if (was !== undefined) out[d.key] = null
  }
  return out
}

/** Grid columns for the definitions, hidden until someone turns them on in Columns. */
export function customColumns<T extends { extensions: unknown }>(defs: FieldDef[] | undefined): GridColumn<T>[] {
  return (defs ?? []).map((d) => ({
    id: `cf-${d.key}`,
    header: d.label,
    defaultHidden: true,
    kind: d.kind === 'date' ? 'date' : d.kind === 'decimal' ? 'number' : 'text',
    value: (row: T) => {
      const v = (row.extensions as Record<string, unknown> | null)?.[d.key]
      return typeof v === 'boolean' ? (v ? 'Yes' : 'No') : (v as string | undefined)
    },
  }))
}
