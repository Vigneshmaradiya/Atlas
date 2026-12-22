import { X } from 'lucide-react'
import type { ReactNode } from 'react'
import { cn } from '@/lib/utils'

/** Tones shared by every pill, tile and chart. Soft tinted background, strong text (AA on both); the dot repeats the tone for scanning. */
export type Tone = 'neutral' | 'success' | 'warning' | 'info' | 'destructive'
const TONE_BOX: Record<Tone, string> = {
  neutral: 'bg-muted text-muted-foreground',
  success: 'bg-success-soft text-success',
  warning: 'bg-warning-soft text-warning',
  info: 'bg-info-soft text-info',
  destructive: 'bg-destructive-soft text-destructive',
}
const TONE_DOT: Record<Tone, string> = { neutral: 'bg-muted-foreground', success: 'bg-success', warning: 'bg-warning', info: 'bg-info', destructive: 'bg-destructive' }

/** A state as a labelled pill. Colour is never the only signal: the text always shows. */
export function StatusPill({ tone = 'neutral', children, className }: { tone?: Tone; children: ReactNode; className?: string }) {
  return (
    <span className={cn('inline-flex h-6 items-center gap-1.5 rounded-pill px-2.5 text-xs font-semibold whitespace-nowrap', TONE_BOX[tone], className)}>
      <span aria-hidden className={cn('size-1.5 rounded-full', TONE_DOT[tone])} />
      {children}
    </span>
  )
}

/** A small pill for a filter value, a count or a tag. With `onRemove` it is a removable filter chip. */
export function Chip({ children, count, onRemove, removeLabel, className }: { children: ReactNode; count?: number | string; onRemove?: () => void; removeLabel?: string; className?: string }) {
  return (
    <span className={cn('inline-flex h-7 items-center gap-1.5 rounded-pill bg-muted px-3 text-xs font-semibold text-foreground', className)}>
      {children}
      {count !== undefined && <span className="rounded-pill bg-card px-1.5 text-[0.6875rem] leading-5 tabular-nums text-muted-foreground shadow-soft">{count}</span>}
      {onRemove && (
        <button type="button" aria-label={removeLabel ?? 'Remove'} onClick={onRemove} className="-mr-1.5 grid size-5 place-items-center rounded-full text-muted-foreground transition-colors hover:bg-card hover:text-foreground">
          <X className="size-3" aria-hidden />
        </button>
      )}
    </span>
  )
}

const initials = (s: string) => s.split(/[^a-zA-Z]+/).filter(Boolean).slice(0, 2).map((p) => p[0].toUpperCase()).join('') || '?'
// Soft pastel discs with dark ink (AA): the colour is picked from the name so one person always looks the same.
const DISCS = ['bg-[#ffd9a8]', 'bg-[#f6c9b0]', 'bg-[#f2d6a8]', 'bg-[#cfe3c8]', 'bg-[#e4d9c6]']
const hash = (s: string) => [...s].reduce((h, c) => (h * 31 + c.charCodeAt(0)) >>> 0, 7)

/** A person as a circle of initials. No photographs: Atlas keeps none. Decorative unless `label` is given. */
export function Avatar({ name, size = 'md', className, label }: { name: string; size?: 'sm' | 'md' | 'lg'; className?: string; label?: string }) {
  return (
    <span role={label ? 'img' : undefined} aria-label={label} aria-hidden={label ? undefined : true}
      className={cn('inline-grid shrink-0 place-items-center rounded-full font-semibold text-[#1b1405] ring-2 ring-card', DISCS[hash(name) % DISCS.length], size === 'sm' && 'size-7 text-[0.6875rem]', size === 'md' && 'size-9 text-xs', size === 'lg' && 'size-12 text-sm', className)}>
      {initials(name)}
    </span>
  )
}

/** Overlapping avatars, as in a team picker. */
export function AvatarGroup({ names, max = 4 }: { names: string[]; max?: number }) {
  return (
    <span className="inline-flex -space-x-2">
      {names.slice(0, max).map((n) => <Avatar key={n} name={n} size="sm" />)}
      {names.length > max && <span className="inline-grid size-7 place-items-center rounded-full bg-muted text-[0.6875rem] font-semibold text-muted-foreground ring-2 ring-card">+{names.length - max}</span>}
    </span>
  )
}
