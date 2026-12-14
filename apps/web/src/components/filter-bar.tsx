import { useId, type ReactNode } from 'react'
import { FieldIdContext } from '@/components/field-context'
import { Label } from '@/components/ui/label'
import { cn } from '@/lib/utils'

/**
 * One filter of a `FilterBar`: a small label ABOVE a control, always. `label` is required, so a filter without a name cannot be written.
 * The label row has a fixed 20px height, so every control in the bar starts on the same line and has the same 44px height, with or
 * without a hint. The control inside (Input, OptionSelect, CurrencySelect, DateField) is wired to the label for you.
 */
export function FilterField({ label, children, width = 'w-56', className }: {
  /** Visible, and the control's accessible name when it has no `aria-label` of its own. */
  label: string
  children: ReactNode
  /** A Tailwind width. Controls fill it; the field never shrinks below it on a wide screen and goes full width on a phone. */
  width?: string
  className?: string
}) {
  const id = useId()
  return (
    <div className={cn('flex min-w-0 max-w-full grow flex-col gap-1.5 [&_[data-slot=select-trigger]]:w-full', width, className)}>
      <Label htmlFor={id} className="h-5 truncate">{label}</Label>
      <FieldIdContext.Provider value={id}>{children}</FieldIdContext.Provider>
    </div>
  )
}

/**
 * The row of filters above a list or report: a card holding labelled fields on one baseline, wrapping cleanly on a narrow screen,
 * with a trailing area (`actions`) for Apply and Reset that lines up with the controls, not with the labels.
 */
export function FilterBar({ children, actions, label = 'Filters', bare, className }: {
  children: ReactNode
  /** Trailing buttons, for example Apply and Reset. Aligned to the controls. */
  actions?: ReactNode
  /** Names the group for screen readers. */
  label?: string
  /** Inside a card already: no card of its own (no fill, ring, shadow or padding). */
  bare?: boolean
  className?: string
}) {
  return (
    <div role="group" data-filter-bar aria-label={label} className={cn('flex flex-wrap items-start gap-x-4 gap-y-4', !bare && 'rounded-card bg-card p-5 shadow-soft ring-1 ring-border/70 sm:p-(--panel-pad)', className)}>
      {children}
      {actions && <div className="flex flex-wrap items-center gap-2 pt-[1.625rem] sm:ml-auto">{actions}</div>}
    </div>
  )
}
