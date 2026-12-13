import { useMutation, useQuery } from '@tanstack/react-query'
import { Download, FileUp } from 'lucide-react'
import { useState } from 'react'
import { useNavigate } from 'react-router'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { ErrorState, PageHeader, Section } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { download } from '@/lib/csv'
import { GuidePanel } from '@/components/guide'
import { data as guide } from '@/help/integrations'

/** Administration > Data: what can be taken out as CSV (and a pointer to bringing data in). */
export default function Data() {
  const navigate = useNavigate()
  const [from, setFrom] = useState('')
  const [to, setTo] = useState('')
  const list = useQuery({ queryKey: ['exports'], queryFn: () => ok(api.GET('/exports')) })

  const run = useMutation({
    mutationFn: async (entity: string) => {
      const query = { ...(from && { from }), ...(to && { to }) }
      const text = await ok(api.GET('/exports/{entity}', { params: { path: { entity }, query }, parseAs: 'text' }))
      // The server already starts the file with a byte-order mark; download() adds its own.
      download(`${entity}.csv`, text.replace(/^﻿/, ''))
      return text.split('\r\n').length - 2
    },
    onSuccess: (rows, entity) => toast.success(`Exported ${rows} rows of ${entity}`),
    onError: (e) => toast.error(e.message),
  })

  return (
    <div className="space-y-6">
      <PageHeader title="Data" description="Take your data out as CSV, or bring it in. Exports run on the server, show only what you may read and are recorded in the audit log." />
      <GuidePanel topic={guide} />

      <Section title="Import" description="Suppliers, customers, products, the chart of accounts, cost centres, opening stock, bills of materials and opening balances.">
        <Button variant="outline" onClick={() => navigate('/imports')}><FileUp className="size-4" aria-hidden />Open data import</Button>
      </Section>

      <Section title="Exports" description="At most 50000 rows per file. Over that, narrow the date range and export in parts.">
        <div className="flex flex-wrap items-end gap-3">
          <div className="space-y-1.5"><Label htmlFor="exp-from">From date</Label><Input id="exp-from" type="date" value={from} onChange={(e) => setFrom(e.target.value)} /></div>
          <div className="space-y-1.5"><Label htmlFor="exp-to">To date</Label><Input id="exp-to" type="date" value={to} onChange={(e) => setTo(e.target.value)} /></div>
        </div>
        {list.error ? <ErrorState error={list.error} onRetry={() => void list.refetch()} /> : (
          <Table aria-label="Available exports">
            <TableHeader><TableRow><TableHead>Data</TableHead><TableHead>Date filter applies to</TableHead><TableHead className="w-40" /></TableRow></TableHeader>
            <TableBody>
              {(list.data ?? []).map((x) => (
                <TableRow key={x.entity}>
                  <TableCell>{x.label}</TableCell>
                  <TableCell>{x.date_field}</TableCell>
                  <TableCell className="text-right">
                    <Button size="sm" variant="outline" disabled={run.isPending} aria-label={`Export ${x.label} as CSV`} onClick={() => run.mutate(x.entity)}>
                      <Download className="size-4" aria-hidden />Export CSV
                    </Button>
                  </TableCell>
                </TableRow>))}
            </TableBody>
          </Table>)}
      </Section>
    </div>
  )
}
