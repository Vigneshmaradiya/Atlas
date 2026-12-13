import { Combobox } from '@base-ui/react/combobox'
import { Check, ChevronDown } from 'lucide-react'
import { useMemo } from 'react'
import { useFieldId } from '@/components/field-context'
import { fieldClass } from '@/components/ui/input'
import { noteCurrencyUsed, useCurrencies, usedCurrencies } from '@/lib/currencies'
import { cn } from '@/lib/utils'

type Item = { value: string; label: string }

/**
 * Chooses a currency from the ISO 4217 catalogue: searchable, written as "EUR - Euro (€)". The company's base currency comes first,
 * then the ones used most on this device, then the rest alphabetically. Everything that picks a currency uses this, so a typo like "RUP" cannot reach the server.
 */
export function CurrencySelect({ value, onChange, label, base, className, id, disabled }: {
  value: string
  onChange: (code: string) => void
  /** Names the control for screen readers. */
  label: string
  /** The company's base currency, listed first. */
  base?: string
  className?: string
  id?: string
  disabled?: boolean
}) {
  const catalogue = useCurrencies()
  const fieldId = useFieldId(id)
  const items = useMemo<Item[]>(() => {
    const used = usedCurrencies()
    const rank = (c: string) => (c === base ? -1 : -(used[c] ?? 0))
    return [...(catalogue.data ?? [])]
      .sort((a, b) => rank(a.code) - rank(b.code) || a.code.localeCompare(b.code))
      .map((c) => ({ value: c.code, label: `${c.code} - ${c.name} (${c.symbol})` }))
  }, [catalogue.data, base])
  // A value the catalogue does not know (an old draft) still shows, so it is never silently replaced.
  const selected = items.find((i) => i.value === value) ?? (value ? { value, label: value } : null)
  return (
    <Combobox.Root items={items} value={selected} onValueChange={(item: Item | null) => { if (item) { noteCurrencyUsed(item.value); onChange(item.value) } }}
      isItemEqualToValue={(a: Item, b: Item) => a.value === b.value} itemToStringLabel={(item: Item) => item.label} disabled={disabled}>
      <div className={cn('relative w-full', className)}>
        <Combobox.Input id={fieldId} aria-label={label} className={cn(fieldClass, "pr-11")} />
        <Combobox.Trigger aria-label={`Show ${label} list`} className="absolute top-1/2 right-2 grid size-7 -translate-y-1/2 place-items-center rounded-full text-muted-foreground transition-colors hover:bg-muted hover:text-foreground">
          <ChevronDown className="size-4" aria-hidden />
        </Combobox.Trigger>
      </div>
      <Combobox.Portal>
        <Combobox.Positioner sideOffset={4} align="start" className="z-50">
          <Combobox.Popup className="max-h-72 w-(--anchor-width) min-w-64 overflow-y-auto rounded-card border bg-popover p-1.5 text-popover-foreground shadow-float">
            <Combobox.Empty className="px-2 py-1.5 text-sm text-muted-foreground">{catalogue.isPending ? 'Loading currencies...' : 'No currency matches.'}</Combobox.Empty>
            <Combobox.List>
              {(item: Item) => (
                <Combobox.Item key={item.value} value={item} className="flex min-h-9 cursor-default items-center justify-between gap-2 rounded-pill px-3.5 py-1.5 text-sm outline-none select-none data-highlighted:bg-accent data-highlighted:text-accent-foreground">
                  <span>{item.label}</span>
                  <Combobox.ItemIndicator><Check className="size-4" aria-hidden /></Combobox.ItemIndicator>
                </Combobox.Item>
              )}
            </Combobox.List>
          </Combobox.Popup>
        </Combobox.Positioner>
      </Combobox.Portal>
    </Combobox.Root>
  )
}
