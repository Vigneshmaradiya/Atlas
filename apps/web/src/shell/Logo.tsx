import { cn } from '@/lib/utils'

/**
 * The Atlas mark: a globe (an atlas is a book of maps) with a brass equator, the one line of record that crosses everything.
 * Single source for the sidebar, landing page, splash and icons. The globe follows the surrounding text colour.
 */
export function LogoMark({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 32 32" fill="none" aria-hidden className={cn('size-8 shrink-0', className)}>
      <circle cx="16" cy="16" r="12.5" stroke="currentColor" strokeWidth="2.4" />
      <ellipse cx="16" cy="16" rx="5.2" ry="12.5" stroke="currentColor" strokeWidth="1.8" />
      <path d="M3.5 16h25" stroke="var(--brass)" strokeWidth="2.6" />
    </svg>
  )
}
