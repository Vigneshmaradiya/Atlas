import { useMutation, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { Field, FormDialog } from '@/components/form'
import type { Fact } from '@/components/record'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { formatMoney, formatRate } from '@/lib/format'

type Kind = components['schemas']['DocKind']
type Doc = { currency: string; base_currency: string; exchange_rate: string; base_total: string }

/** The facts that show what a foreign-currency document is worth in the company's base currency. Nothing for a base-currency document. */
export function fxFacts(h: Doc): Fact[] {
  if (h.currency === h.base_currency) return []
  return [
    { label: 'Exchange rate', value: `1 ${h.currency} = ${formatRate(h.exchange_rate)} ${h.base_currency}` },
    { label: 'In base currency', value: formatMoney(h.base_total, h.base_currency) },
  ]
}

/** Lets someone with the right change the rate of a DRAFT; once posted, the rate is frozen by the database. */
export function SetRate({ kind, id, current, currency, base, queryKeys }: { kind: Kind; id: string; current: string; currency: string; base: string; queryKeys: string[][] }) {
  const qc = useQueryClient()
  const [open, setOpen] = useState(false)
  const [rate, setRate] = useState(current)
  const save = useMutation({
    mutationFn: () => ok(api.PUT('/currencies/document-rate', { body: { kind, id, rate } })),
    onSuccess: async () => { setOpen(false); await Promise.all(queryKeys.map((queryKey) => qc.invalidateQueries({ queryKey }))) },
  })
  if (currency === base) return null
  return (
    <>
      <Button variant="outline" onClick={() => { setRate(current); setOpen(true) }}>Set exchange rate</Button>
      <FormDialog title="Set exchange rate" description={`How many ${base} one ${currency} is worth on this document. It is frozen when the document is posted.`}
        open={open} onOpenChange={setOpen} onSubmit={() => save.mutate()} pending={save.isPending} error={save.error} submitLabel="Save rate">
        <Field label={`1 ${currency} = ? ${base}`} htmlFor="dr-rate"><Input id="dr-rate" required inputMode="decimal" value={rate} onChange={(e) => setRate(e.target.value)} /></Field>
      </FormDialog>
    </>
  )
}
