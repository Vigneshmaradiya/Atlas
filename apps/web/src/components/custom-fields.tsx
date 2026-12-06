import { useQuery } from '@tanstack/react-query'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { OptionSelect } from '@/components/controls'
import { Field } from '@/components/form'
import type { GridColumn } from '@/components/data-grid/types'
import { Checkbox } from '@/components/ui/checkbox'
import { Input } from '@/components/ui/input'

export type FieldDef = components['schemas']['FieldDef']
export type CustomEntity = 'supplier' | 'product'
/** What a form holds for each field while it is open: text as typed, a decimal as a string, a boolean as a boolean. */
export type CustomValues = Record<string, string | boolean>

export function useCustomFields(entity: CustomEntity) {
  return useQuery({ queryKey: ['custom-fields', entity], queryFn: () => ok(api.GET('/custom-fields', { params: { query: { entity } } })) })
}

const NOT_SET = '__none__'

/** One control per active definition, laid out like the standard fields. Native constraints give the field-level messages. */
export function CustomFieldInputs({ defs, values, onChange }: { defs: FieldDef[] | undefined; values: CustomValues; onChange: (v: CustomValues) => void }) {
  const active = (defs ?? []).filter((d) => d.active)
  if (!active.length) return null
  const set = (key: string, v: string | boolean) => onChange({ ...values, [key]: v })
  return (
    <>
      {active.map((d) => {
        const id = `cf-${d.key}`
        const v = values[d.key]
        const scale = d.scale ?? 2
        return (
          <Field key={d.id} label={d.label} htmlFor={id}>
            {d.kind === 'boolean' ? (
              <div className="flex h-9 items-center"><Checkbox id={id} aria-label={d.label} checked={v === true} onCheckedChange={(c) => set(d.key, !!c)} /></div>
            ) : d.kind === 'select' ? (
              <OptionSelect label={d.label} className="w-full" value={typeof v === 'string' && v ? v : NOT_SET}
                onChange={(x) => set(d.key, x === NOT_SET ? '' : x)} options={[{ value: NOT_SET, label: 'Not set' }, ...d.options.map((o) => ({ value: o, label: o }))]} />
            ) : d.kind === 'date' ? (
              <Input id={id} type="date" required={d.required} value={typeof v === 'string' ? v : ''} onChange={(e) => set(d.key, e.target.value)} />
            ) : d.kind === 'decimal' ? (
              <Input id={id} inputMode="decimal" required={d.required} value={typeof v === 'string' ? v : ''} onChange={(e) => set(d.key, e.target.value)}
                pattern={scale === 0 ? '-?[0-9]+' : `-?[0-9]+([.][0-9]{1,${scale}})?`} title={`A number with up to ${scale} decimal places`} />
            ) : (
              <Input id={id} required={d.required} maxLength={d.max_length ?? 200} value={typeof v === 'string' ? v : ''} onChange={(e) => set(d.key, e.target.value)} />
            )}
          </Field>
        )
      })}
    </>
  )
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
