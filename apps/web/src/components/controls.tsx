import { Search, X } from 'lucide-react'
import { useEffect, useState } from 'react'
import { Input } from '@/components/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { cn } from '@/lib/utils'

export type Option = { value: string; label: string }

/** A dropdown for choosing one value: keyboard and screen-reader support from the primitive, one look everywhere. */
export function OptionSelect({ value, onChange, options, label, className }: {
  value: string
  onChange: (value: string) => void
  options: Option[]
  /** Names the control for screen readers. */
  label: string
  className?: string
}) {
  const items = options.map((o) => ({ value: o.value, label: o.label }))
  return (
    <Select items={items} value={value} onValueChange={(v) => onChange(String(v ?? ''))}>
      <SelectTrigger aria-label={label} className={cn('h-9 min-w-36', className)}>
        <SelectValue />
      </SelectTrigger>
      <SelectContent alignItemWithTrigger={false} align="start">
        {options.map((o) => <SelectItem key={o.value} value={o.value}>{o.label}</SelectItem>)}
      </SelectContent>
    </Select>
  )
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
    <div className={cn('relative w-72 max-w-full', className)}>
      <Search className="pointer-events-none absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" aria-hidden />
      <Input type="search" aria-label={label} placeholder={placeholder} value={text} onChange={(e) => setText(e.target.value)} className="h-9 pl-8 pr-8 [&::-webkit-search-cancel-button]:appearance-none" />
      {text && (
        <button type="button" aria-label="Clear search" onClick={() => { setText(''); onSearch('') }}
          className="absolute right-1.5 top-1/2 grid size-6 -translate-y-1/2 place-items-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground">
          <X className="size-3.5" aria-hidden />
        </button>
      )}
    </div>
  )
}
