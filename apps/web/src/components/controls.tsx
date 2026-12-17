import { Search, X } from 'lucide-react'
import { useEffect, useState } from 'react'
import { useFieldId } from '@/components/field-context'
import { fieldClass, Input } from '@/components/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { cn } from '@/lib/utils'

export type Option = { value: string; label: string; disabled?: boolean }

/**
 * A dropdown for choosing one value: keyboard and screen-reader support from the primitive, one look everywhere (a 44px pill).
 * `label` names the control for screen readers; put it inside a `Field` or `FilterField` so the same name is also visible above it.
 */
export function OptionSelect({ value, onChange, options, label, className, id, size }: {
  value: string
  onChange: (value: string) => void
  options: Option[]
  /** Names the control for screen readers. */
  label: string
  className?: string
  id?: string
  /** `sm` is the 36px height for dense toolbars and grids. */
  size?: 'sm'
}) {
  const items = options.map((o) => ({ value: o.value, label: o.label }))
  const fieldId = useFieldId(id)
  // No options (an empty list loaded, or a permission gap): say so in a disabled field instead of an empty box with a popup that has nothing in it.
  if (options.length === 0) return <div id={fieldId} role="combobox" aria-label={label} aria-disabled="true" aria-expanded="false" className={cn(fieldClass, 'flex items-center text-muted-foreground opacity-60', size === 'sm' && 'h-(--control-sm)', className)}>No options</div>
  return (
    <Select items={items} value={value} onValueChange={(v) => onChange(String(v ?? ''))}>
      <SelectTrigger id={fieldId} aria-label={label} size={size === 'sm' ? 'sm' : 'default'} className={cn('min-w-36 max-sm:h-auto max-sm:min-h-(--control-md) max-sm:rounded-3xl max-sm:whitespace-normal max-sm:data-[size=sm]:min-h-(--control-sm)', className)}>
        <SelectValue />
      </SelectTrigger>
      <SelectContent alignItemWithTrigger={false} align="start">
        {options.map((o) => <SelectItem key={o.value} value={o.value} disabled={o.disabled}>{o.label}</SelectItem>)}
      </SelectContent>
    </Select>
  )
}

/** A date input: the native picker (keyboard and screen-reader support for free) in the one field look. Name it with a `Field` or `aria-label`. */
export function DateField({ value, onChange, label, id, className, min, max, required, disabled }: {
  value: string
  onChange: (value: string) => void
  label?: string
  id?: string
  className?: string
  min?: string
  max?: string
  required?: boolean
  disabled?: boolean
}) {
  return <Input id={id} type="date" aria-label={label} value={value} min={min} max={max} required={required} disabled={disabled} className={cn('min-w-44', className)} onChange={(e) => onChange(e.target.value)} />
}

/** Search box with an icon and a clear button. Waits a moment after typing so each keystroke is not a request. */
export function SearchField({ value, onSearch, label, placeholder, className, delay = 250 }: {
  value: string
  onSearch: (value: string) => void
  label: string
  placeholder?: string
  className?: string
  delay?: number
}) {
  const [text, setText] = useState(value)
  // A value changed from outside (a cleared filter, a saved view) replaces what is typed.
  const [seen, setSeen] = useState(value)
  if (value !== seen) { setSeen(value); setText(value) }
  useEffect(() => {
    if (text === value) return
    const t = setTimeout(() => onSearch(text), delay)
    return () => clearTimeout(t)
  }, [text, value, delay, onSearch])
  return (
    <div className={cn('relative w-96 max-w-full', className)}>
      <Search className="pointer-events-none absolute left-4 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" aria-hidden />
      <Input type="search" aria-label={label} placeholder={placeholder} value={text} onChange={(e) => setText(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter') onSearch(text) }} className="pl-11 pr-11 [&::-webkit-search-cancel-button]:appearance-none" />
      {text && (
        <button type="button" aria-label="Clear search" onClick={() => { setText(''); onSearch('') }}
          className="absolute right-2 top-1/2 grid size-7 -translate-y-1/2 place-items-center rounded-full text-muted-foreground transition-colors hover:bg-muted hover:text-foreground">
          <X className="size-3.5" aria-hidden />
        </button>
      )}
    </div>
  )
}
