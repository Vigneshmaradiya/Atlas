import { cn } from '@/lib/utils'

export type StatusTab = { value: string; label: string; count?: number }

/**
 * Tabs with counts above a list ("All 3,000, Draft 750, ..."): one click narrows a long list to a state.
 * A tab list, not links, because it filters the page in place; arrow keys move between tabs.
 */
export function StatusTabs({ label, tabs, value, onChange }: { label: string; tabs: StatusTab[]; value: string; onChange: (v: string) => void }) {
  const move = (i: number, d: number) => { const t = tabs[(i + d + tabs.length) % tabs.length]; onChange(t.value); document.getElementById(`tab-${label}-${t.value}`)?.focus() }
  return (
    <div role="tablist" aria-label={label} className="flex gap-1.5 overflow-x-auto px-5 pt-5 pb-1">
      {tabs.map((t, i) => {
        const on = t.value === value
        return (
          <button key={t.value} id={`tab-${label}-${t.value}`} type="button" role="tab" aria-selected={on} tabIndex={on ? 0 : -1}
            onClick={() => onChange(t.value)}
            onKeyDown={(e) => { if (e.key === 'ArrowRight') { e.preventDefault(); move(i, 1) } else if (e.key === 'ArrowLeft') { e.preventDefault(); move(i, -1) } }}
            className={cn('flex h-(--control-sm) shrink-0 items-center gap-2 rounded-pill px-4 text-sm font-semibold whitespace-nowrap text-muted-foreground transition-colors hover:bg-muted hover:text-foreground focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring',
              on && 'bg-primary text-primary-foreground hover:bg-primary hover:text-primary-foreground')}>
            {t.label}
            {t.count !== undefined && <span className={cn('rounded-pill px-1.5 text-xs leading-5 tabular-nums', on ? 'bg-primary-foreground/20 text-primary-foreground' : 'bg-muted text-muted-foreground')}>{t.count.toLocaleString('en-IN')}</span>}
          </button>
        )
      })}
    </div>
  )
}
