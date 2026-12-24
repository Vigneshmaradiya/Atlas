import { useMe } from '@/shell/me'

const day = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'long', year: 'numeric' })

/** Shown above the app, only for an organisation that really is a demo (ADR 0042): it says what will happen to THIS organisation's data.
 * The operator's own organisation gets nothing. The shell waits for /me before it draws, so the banner is in the first layout. */
export function DemoBanner() {
  const demo = useMe().me?.demo
  if (!demo) return null
  return (
    <div role="status" className="shrink-0 bg-warning-soft px-4 py-1.5 text-center text-sm text-warning">
      <strong>Demo:</strong>{' '}
      {demo.kind === 'shared'
        ? 'you share this organisation with other visitors, and it is reset every night.'
        : `this organisation and its data are deleted${demo.expires_at ? ` on ${day.format(new Date(demo.expires_at))}` : ' after a few days'}.`}{' '}
      Do not enter real data.
    </div>
  )
}
