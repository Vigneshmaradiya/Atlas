import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { OptionSelect } from '@/components/controls'
import { PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { useMe } from '@/shell/me'
import { Field } from '@/components/form'
import { useCompany } from '../CompanyPicker'
import { PostingRules } from '../PostingRules'
import { GuidePanel } from '@/components/guide'
import { postingRules as guide } from '@/help/finance'

const NONE = 'none'
// Each mapping needs a posting account of one type (the server checks the same rule).
const SLOTS = [
  { key: 'payable_account_id', label: 'Payable account', type: 'liability', hint: 'Credited when an invoice is posted.' },
  { key: 'grni_account_id', label: 'GRNI account', type: 'liability', hint: 'Goods received not invoiced (clearing).' },
  { key: 'expense_account_id', label: 'Purchase expense account', type: 'expense', hint: 'Debited for the part of an invoice not yet received.' },
  { key: 'bank_account_id', label: 'Bank account', type: 'asset', hint: 'Credited when a payment is posted, debited when a customer receipt is posted.' },
  { key: 'receivable_account_id', label: 'Receivable account', type: 'asset', hint: 'Debited when a customer invoice is posted, credited by a receipt.' },
  { key: 'revenue_account_id', label: 'Revenue account', type: 'income', hint: 'Credited when a customer invoice is posted (net of any tax booked to the tax code accounts).' },
  { key: 'fx_gain_account_id', label: 'Exchange gain account', type: 'income', hint: 'Credited when a foreign-currency invoice is settled for more (receipt) or less (payment) than it was booked at.' },
  { key: 'fx_loss_account_id', label: 'Exchange loss account', type: 'expense', hint: 'Debited when it is settled for less (receipt) or more (payment). Must not need a cost centre.' },
] as const
type Key = (typeof SLOTS)[number]['key']

/** Account mapping per company plus the tenant-wide three-way match tolerance. Without the mapping, posting an invoice is refused. */
export default function FinanceSettings() {
  const qc = useQueryClient()
  const canWrite = useMe().can('finance.settings')
  const { companyId, picker } = useCompany()
  const [edits, setEdits] = useState<Partial<Record<Key, string>>>({})
  const [tolerance, setTolerance] = useState<string | null>(null)

  const accounts = useQuery({
    queryKey: ['accounts', companyId], enabled: !!companyId,
    queryFn: () => ok(api.GET('/accounts', { params: { query: { company_id: companyId } } })),
  })
  const settings = useQuery({
    queryKey: ['finance-account-settings', companyId], enabled: !!companyId,
    queryFn: () => ok(api.GET('/finance/account-settings', { params: { query: { company_id: companyId } } })),
  })
  const ap = useQuery({ queryKey: ['ap-settings'], queryFn: () => ok(api.GET('/finance/ap-settings')) })

  const value = (k: Key) => edits[k] ?? settings.data?.[k] ?? NONE
  const save = useMutation({
    mutationFn: async () => {
      await ok(api.PUT('/finance/account-settings', { body: {
        company_id: companyId,
        payable_account_id: value('payable_account_id') === NONE ? null : value('payable_account_id'),
        grni_account_id: value('grni_account_id') === NONE ? null : value('grni_account_id'),
        expense_account_id: value('expense_account_id') === NONE ? null : value('expense_account_id'),
        bank_account_id: value('bank_account_id') === NONE ? null : value('bank_account_id'),
        receivable_account_id: value('receivable_account_id') === NONE ? null : value('receivable_account_id'),
        revenue_account_id: value('revenue_account_id') === NONE ? null : value('revenue_account_id'),
        fx_gain_account_id: value('fx_gain_account_id') === NONE ? null : value('fx_gain_account_id'),
        fx_loss_account_id: value('fx_loss_account_id') === NONE ? null : value('fx_loss_account_id'),
      } }))
      if (tolerance !== null) await ok(api.PUT('/finance/ap-settings', { body: { match_tolerance_percent: tolerance } }))
    },
    onSuccess: async () => {
      toast.success('Finance settings saved')
      setEdits({}); setTolerance(null)
      await qc.invalidateQueries({ queryKey: ['finance-account-settings'] })
      await qc.invalidateQueries({ queryKey: ['ap-settings'] })
    },
  })
  const submit = (e: FormEvent) => { e.preventDefault(); save.mutate() }

  return (
    <div className="space-y-6">
    <form onSubmit={submit} className="space-y-6">
      <PageHeader title="Finance settings" description="Which accounts supplier and customer invoices, payments and receipts post to, and how far a supplier invoice may differ from the order and receipts."
        actions={picker && <Field label="Company" className="w-60">{picker}</Field>} />
      <GuidePanel topic={guide} />
      <section aria-labelledby="fs-accounts" className="space-y-4 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
        <h2 id="fs-accounts" className="text-base font-semibold">Account mapping</h2>
        <p className="text-xs text-muted-foreground">Each list shows only active accounts you can post to, of the type that slot needs (the server checks the same rule), so a missing account usually has the wrong type or is a header.</p>
        <div className="grid gap-4 sm:grid-cols-2">
          {SLOTS.map((s) => (
            <div key={s.key} className="space-y-1.5">
              <Label>{s.label}</Label>
              <OptionSelect label={s.label} className="w-full" value={value(s.key)} onChange={(v) => setEdits({ ...edits, [s.key]: v })}
                options={[{ value: NONE, label: 'Not set' }, ...(accounts.data ?? [])
                  .filter((a) => a.account_type === s.type && a.postable && a.active)
                  .map((a) => ({ value: a.id, label: `${a.code} ${a.name}` }))]} />
              <p className="text-xs text-muted-foreground">{s.hint}</p>
            </div>
          ))}
        </div>
      </section>
      <section aria-labelledby="fs-match" className="space-y-4 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
        <h2 id="fs-match" className="text-base font-semibold">Three-way match</h2>
        <div className="max-w-xs space-y-1.5">
          <Label htmlFor="fs-tolerance">Match tolerance (%)</Label>
          <Input id="fs-tolerance" inputMode="decimal" pattern="[0-9]{1,3}(\.[0-9]{1,2})?" value={tolerance ?? ap.data?.match_tolerance_percent ?? ''} onChange={(e) => setTolerance(e.target.value)} />
          <p className="text-xs text-muted-foreground">0-100. Applies to every company. 0 means an exact match.</p>
        </div>
      </section>
      {save.error && <p role="alert" className="text-sm text-destructive">{save.error.message}</p>}
      <div className="flex justify-end">
        <Button type="submit" disabled={!canWrite || save.isPending || !companyId}>Save settings</Button>
      </div>
    </form>
    <PostingRules companyId={companyId} />
    </div>
  )
}
