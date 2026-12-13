import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Check, Circle } from 'lucide-react'
import { useState, type FormEvent } from 'react'
import { Link } from 'react-router'
import { toast } from 'sonner'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { ErrorState, PageHeader, TableSkeleton } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { CurrencySelect } from '@/components/currency-select'
import { GuidePanel } from '@/components/guide'
import { setup as guide } from '@/help/organisation'
import { OptionSelect } from '@/components/controls'

const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December']

/** The first-run wizard: an organisation with no company picks a starting pack and everything is created in one go. */
function Wizard({ onDone }: { onDone: () => void }) {
  const packs = useQuery({ queryKey: ['setup', 'packs'], queryFn: () => ok(api.GET('/setup/packs')) })
  const [name, setName] = useState('')
  const [country, setCountry] = useState('')
  const [currency, setCurrency] = useState('')
  const [month, setMonth] = useState(1)
  const [pack, setPack] = useState('')
  const apply = useMutation({
    mutationFn: () => ok(api.POST('/setup/apply', { body: { organisation_name: name, country, currency, fiscal_year_start_month: month, industry_pack: pack } })),
    onSuccess: () => { toast.success('Your organisation is set up'); onDone() },
  })
  const submit = (e: FormEvent) => { e.preventDefault(); apply.mutate() }
  return (
    <form onSubmit={submit} className="max-w-2xl space-y-6 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-6" aria-label="Set up your organisation">
      <section className="space-y-4">
        <h2 className="text-base font-semibold">1. Your organisation</h2>
        <div className="space-y-1.5"><Label htmlFor="s-name">Organisation name</Label><Input id="s-name" value={name} onChange={(e) => setName(e.target.value)} maxLength={200} required /></div>
        <div className="grid gap-4 sm:grid-cols-3">
          <div className="space-y-1.5"><Label htmlFor="s-country">Country (2 letters)</Label><Input id="s-country" value={country} onChange={(e) => setCountry(e.target.value)} minLength={2} maxLength={2} placeholder="GB" required /></div>
          <div className="space-y-1.5"><Label htmlFor="s-currency">Currency</Label><CurrencySelect id="s-currency" label="Currency" value={currency} onChange={setCurrency} /></div>
          <div className="space-y-1.5">
            <Label htmlFor="s-month">Fiscal year starts</Label>
            <OptionSelect label="Fiscal year starts" className="w-full" value={String(month)} onChange={(v) => setMonth(Number(v))} options={MONTHS.map((m, i) => ({ value: String(i + 1), label: m }))} />
          </div>
        </div>
      </section>
      <fieldset className="space-y-3">
        <legend className="text-base font-semibold">2. What kind of business</legend>
        {packs.error && <ErrorState error={packs.error} onRetry={() => packs.refetch()} />}
        <div className="grid gap-3 sm:grid-cols-2">
          {packs.data?.map((p) => (
            <label key={p.id} className="flex cursor-pointer gap-3 rounded-dense border p-3 transition-colors hover:bg-accent/50 has-[:checked]:border-ring/70">
              <input type="radio" name="pack" value={p.id} checked={pack === p.id} onChange={() => setPack(p.id)} className="mt-1" required />
              <span className="grid gap-0.5">
                <span className="font-medium">{p.label}</span>
                <span className="text-xs text-muted-foreground">{p.about}</span>
                <span className="text-xs text-muted-foreground">Units: {p.units.join(', ')}{p.warehouse ? `. Warehouse: ${p.warehouse}` : '. No warehouse'}</span>
              </span>
            </label>
          ))}
        </div>
      </fieldset>
      <p className="text-sm text-muted-foreground">This creates your company, a starter chart of accounts, twelve monthly fiscal periods, the units and warehouse of the pack, and switches the pack&apos;s modules on. Everything can be changed afterwards.</p>
      {apply.error && <p role="alert" className="text-sm text-destructive">{apply.error.message}</p>}
      <Button type="submit" disabled={apply.isPending || !pack}>Set up my organisation</Button>
    </form>
  )
}

export default function Setup() {
  const qc = useQueryClient()
  const status = useQuery({ queryKey: ['setup', 'status'], queryFn: () => ok(api.GET('/setup/status')) })
  const refresh = () => Promise.all([qc.invalidateQueries({ queryKey: ['setup'] }), qc.invalidateQueries({ queryKey: ['me'] }), qc.invalidateQueries({ queryKey: ['companies'] })])
  return (
    <div className="space-y-6">
      <PageHeader title="Setup" description="What your organisation still needs before it is ready for daily work. It is worked out from your real data, so it is always current." />
      <GuidePanel topic={guide} />
      {status.error && <ErrorState error={status.error} onRetry={() => status.refetch()} />}
      {status.isPending && <TableSkeleton rows={4} cols={2} />}
      {status.data?.needs_company && <Wizard onDone={() => void refresh()} />}
      {status.data && (
        <section aria-label="Setup checklist" className="max-w-2xl">
          {status.data.complete && <p className="mb-3 text-sm text-muted-foreground">Everything is done.</p>}
          <ol className="divide-y rounded-card bg-card shadow-soft ring-1 ring-border/70">
            {status.data.items.map((i) => (
              <li key={i.key} className="flex items-center gap-3 p-4">
                {i.done ? <Check className="size-4 text-success" aria-label="Done" /> : <Circle className="size-4 text-muted-foreground" aria-label="To do" />}
                <span className={i.done ? 'flex-1 text-muted-foreground line-through' : 'flex-1 font-medium'}>{i.label}</span>
                {!i.done && i.key !== 'company' && <Button variant="outline" size="sm" render={<Link to={i.href} />}>Open</Button>}
              </li>
            ))}
          </ol>
        </section>
      )}
    </div>
  )
}
