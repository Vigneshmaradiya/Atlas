import type { CustomValues, FieldDef } from '@/components/custom-fields-lib'
import { OptionSelect } from '@/components/controls'
import { Field } from '@/components/form'
import { Checkbox } from '@/components/ui/checkbox'
import { Input } from '@/components/ui/input'

const NOT_SET = '__none__'

/** One control per active definition, laid out like the standard fields. Native constraints give the field-level messages. */
export function CustomFieldInputs({ defs, values, onChange, idPrefix = 'cf' }: { defs: FieldDef[] | undefined; values: CustomValues; onChange: (v: CustomValues) => void; idPrefix?: string }) {
  const active = (defs ?? []).filter((d) => d.active)
  if (!active.length) return null
  const set = (key: string, v: string | boolean) => onChange({ ...values, [key]: v })
  return (
    <>
      {active.map((d) => {
        const id = `${idPrefix}-${d.key}`
        const v = values[d.key]
        const scale = d.scale ?? 2
        return (
          <Field key={d.id} label={d.label} htmlFor={id}>
            {d.kind === 'boolean' ? (
              <div className="flex h-9 items-center"><Checkbox id={id} aria-label={d.label} checked={v === true} onCheckedChange={(c) => set(d.key, !!c)} /></div>
            ) : d.kind === 'select' ? (
              <OptionSelect label={idPrefix === 'cf' ? d.label : `${d.label} (${idPrefix})`} className="w-full" value={typeof v === 'string' && v ? v : NOT_SET}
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
