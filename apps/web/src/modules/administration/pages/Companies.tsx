import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useMemo, useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok, done } from '@/api/call'
import type { components } from '@/api/schema'
import { SearchField } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { EmptyState, PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { useMe } from '@/shell/me'

type Company = components['schemas']['Company']

export default function Companies() {
  const qc = useQueryClient()
  const { can } = useMe()
  const canWrite = can('company.write')
  const [q, setQ] = useState('')
  const [open, setOpen] = useState(false)
  const [name, setName] = useState('')
  const companies = useQuery({ queryKey: ['companies'], queryFn: () => ok(api.GET('/companies')) })
  const create = useMutation({
    mutationFn: () => done(api.POST('/companies', { body: { name } })),
    onSuccess: () => { toast.success(`${name} added`); setOpen(false); setName(''); return qc.invalidateQueries({ queryKey: ['companies'] }) },
  })
  const columns = useMemo<GridColumn<Company>[]>(() => [
    { id: 'name', header: 'Company', sortable: true, value: (c) => c.name, render: (c) => <span className="font-medium">{c.name}</span> },
    { id: 'id', header: 'Id', kind: 'mono', value: (c) => c.id, defaultHidden: true },
  ], [])
  const shown = companies.data?.filter((c) => c.name.toLowerCase().includes(q.trim().toLowerCase()))
  return (
    <div className="space-y-6">
      <PageHeader title="Companies" description="The legal entities in your organisation. Orders, numbering and warehouses belong to a company."
        actions={canWrite && <Button onClick={() => { create.reset(); setOpen(true) }}>Add company</Button>} />
      <DataGrid caption="Companies" columns={columns} rows={shown} getRowId={(c) => c.id} loading={companies.isFetching} error={companies.error} onRetry={() => companies.refetch()}
        empty={<EmptyState title="No companies yet" hint={canWrite ? 'Add your first legal entity.' : undefined} />}
        toolbar={<SearchField label="Search companies" placeholder="Search company name" value={q} onSearch={setQ} />} />
      <FormDialog title="Add company" open={open} onOpenChange={setOpen} onSubmit={() => create.mutate()} pending={create.isPending} error={create.error} submitLabel="Add company">
        <Field label="Legal name" htmlFor="c-name"><Input id="c-name" value={name} onChange={(e) => setName(e.target.value)} maxLength={200} required /></Field>
      </FormDialog>
    </div>
  )
}
