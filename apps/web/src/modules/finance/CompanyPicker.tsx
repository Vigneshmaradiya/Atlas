import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { OptionSelect } from '@/components/controls'

const KEY = 'atlas.company'

/** Finance screens work on one company at a time. Returns the chosen company id (the first company until one is picked) and the select. */
export function useCompany() {
  const companies = useQuery({ queryKey: ['companies'], queryFn: () => ok(api.GET('/companies')) })
  // The choice is remembered across pages and visits, so every finance screen opens on the company you last worked in.
  const [picked, setPickedState] = useState(() => localStorage.getItem(KEY) ?? '')
  const setPicked = (id: string) => { localStorage.setItem(KEY, id); setPickedState(id) }
  const options = (companies.data ?? []).map((c) => ({ value: c.id, label: c.name }))
  const companyId = options.some((o) => o.value === picked) ? picked : options[0]?.value || ''
  const picker = options.length > 1
    ? <OptionSelect label="Company" value={companyId} onChange={setPicked} options={options} />
    : null
  return { companyId, picker, companies }
}
