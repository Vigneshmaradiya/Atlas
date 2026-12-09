import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { OptionSelect } from '@/components/controls'

/** Finance screens work on one company at a time. Returns the chosen company id (the first company until one is picked) and the select. */
export function useCompany() {
  const companies = useQuery({ queryKey: ['companies'], queryFn: () => ok(api.GET('/companies')) })
  const [picked, setPicked] = useState('')
  const options = (companies.data ?? []).map((c) => ({ value: c.id, label: c.name }))
  const companyId = picked || options[0]?.value || ''
  const picker = options.length > 1
    ? <OptionSelect label="Company" value={companyId} onChange={setPicked} options={options} />
    : null
  return { companyId, picker, companies }
}
