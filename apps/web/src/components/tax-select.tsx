import { useQuery } from '@tanstack/react-query'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { OptionSelect } from '@/components/controls'
import { noTax, type TaxPick } from './tax-pick'

const NONE = 'none'

/** Chooses a tax code or group of the right side (output for sales, input for purchases). Reads need `tax_code.read`, which everyone has. */
export function TaxSelect({ side, label, value, onChange, className }: {
  side: 'output' | 'input'
  label: string
  value: TaxPick
  onChange: (p: TaxPick) => void
  className?: string
}) {
  const codes = useQuery({ queryKey: ['tax-codes'], queryFn: () => ok(api.GET('/tax/codes')) })
  const groups = useQuery({ queryKey: ['tax-groups'], queryFn: () => ok(api.GET('/tax/groups')) })
  const options = [
    { value: NONE, label: 'Default or none' },
    ...(codes.data ?? []).filter((c) => c.kind === side && (c.active || c.id === value.code)).map((c) => ({ value: `c:${c.id}`, label: `${c.code} ${c.rate}%${c.price_inclusive ? ' incl.' : ''}` })),
    ...(groups.data ?? []).filter((g) => g.kind === side && (g.active || g.id === value.group)).map((g) => ({ value: `g:${g.id}`, label: `${g.code} (group)` })),
  ]
  const current = value.code ? `c:${value.code}` : value.group ? `g:${value.group}` : NONE
  return (
    <OptionSelect label={label} className={className ?? 'w-full'} value={current} options={options}
      onChange={(v) => onChange(v.startsWith('c:') ? { code: v.slice(2), group: '' } : v.startsWith('g:') ? { code: '', group: v.slice(2) } : noTax)} />
  )
}
