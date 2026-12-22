import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { EmptyState, ErrorState, PageHeader, TableSkeleton } from '@/components/page'
import { AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle } from '@/components/ui/alert-dialog'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { GuidePanel, HelpHint } from '@/components/guide'
import { modules as guide } from '@/help/organisation'
import { CodeChip } from '@/components/cells'

type Module = components['schemas']['ModuleRow']

const ABOUT: Record<string, string> = {
  administration: 'Users, roles, companies and this page.',
  'master-data': 'Products and unit conversions every other module uses.',
  inventory: 'Stock balances, the movement ledger, warehouses and reorder levels.',
  procurement: 'Suppliers, purchase orders, approvals and goods receipts.',
  controlling: 'Cost centres, budgets and actual-versus-budget reports.',
  manufacturing: 'Bills of materials, production orders and component shortages.',
}

/** Business modules on the roadmap (ADR 0020). Display only: nothing here can be switched, and none has code yet. Not offered as available. */
const COMING = [
  { name: 'Maintenance', code: 'PM', about: 'Equipment, preventive plans and work orders.' },
  { name: 'People', code: 'HCM', about: 'Employees, time off and payroll inputs.' },
]

export default function Modules() {
  const qc = useQueryClient()
  const [confirm, setConfirm] = useState<Module>()
  const modules = useQuery({ queryKey: ['modules'], queryFn: () => ok(api.GET('/modules')) })
  const label = (id: string) => modules.data?.find((m) => m.id === id)?.label ?? id
  const set = useMutation({
    mutationFn: async (m: Module) => ok(api.PUT('/modules/{id}', { params: { path: { id: m.id } }, body: { enabled: !m.enabled } })),
    onSuccess: (rows, m) => {
      qc.setQueryData(['modules'], rows)
      toast.success(`${m.label} turned ${m.enabled ? 'off' : 'on'}`)
      // Navigation and routes follow the organisation's modules, so refresh who-am-I.
      return qc.invalidateQueries({ queryKey: ['me'] })
    },
    onError: (e) => toast.error(e.message),
    onSettled: () => setConfirm(undefined),
  })
  const change = (m: Module) => (m.enabled ? setConfirm(m) : set.mutate(m))

  return (
    <div className="space-y-6">
      <PageHeader title="Modules" description="Choose which parts of Atlas your organisation uses. Turning a module off hides it for everyone and keeps its data." />
      <GuidePanel topic={guide} />
      {modules.error && <ErrorState error={modules.error} onRetry={() => modules.refetch()} />}
      {modules.isPending && <TableSkeleton rows={4} cols={2} />}
      {modules.data?.length === 0 && <EmptyState title="No modules" />}
      <ul className="divide-y rounded-card bg-card shadow-soft ring-1 ring-border/70">
        {modules.data?.map((m) => (
          <li key={m.id} className="flex flex-wrap items-center gap-4 p-4">
            <div className="min-w-0 flex-1">
              <div className="flex items-center gap-2">
                <span className="font-medium">{m.label}</span>
                <Badge variant={m.enabled ? 'success' : 'neutral'}>{m.enabled ? 'On' : 'Off'}</Badge>
              </div>
              <p className="text-sm text-muted-foreground">{ABOUT[m.id]}{m.requires.length > 0 && ` Needs ${m.requires.map(label).join(', ')}.`}</p>
            </div>
            {m.switchable
              ? <Button variant="outline" size="sm" aria-label={`${m.enabled ? 'Turn off' : 'Turn on'} ${m.label}`} disabled={set.isPending} onClick={() => change(m)}>{m.enabled ? 'Turn off' : 'Turn on'}</Button>
              : <span className="flex items-center gap-1 text-sm text-muted-foreground">Always on<HelpHint label={`Why can't I turn off ${m.label}?`}>{m.label} is a core module that every organisation uses, so it has no switch. Only the optional modules can be turned off.</HelpHint></span>}
          </li>
        ))}
      </ul>
      <section aria-labelledby="planned" className="space-y-3">
        <h2 id="planned" className="text-base font-semibold">Planned</h2>
        <ul className="divide-y rounded-card bg-card shadow-soft ring-1 ring-border/70">
          {COMING.map((c) => (
            <li key={c.code} className="flex flex-wrap items-center gap-4 p-4">
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2">
                  <span className="font-medium">{c.name}</span>
                  <CodeChip>{c.code}</CodeChip>
                  <Badge variant="neutral">Planned, no code yet</Badge>
                </div>
                <p className="text-sm text-muted-foreground">{c.about}</p>
              </div>
            </li>
          ))}
        </ul>
      </section>
      <AlertDialog open={!!confirm} onOpenChange={(o) => !o && setConfirm(undefined)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Turn off {confirm?.label}?</AlertDialogTitle>
            <AlertDialogDescription>It disappears for everyone in your organisation at once. Nothing is deleted; turn it on again to get it back.</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction onClick={(e) => { e.preventDefault(); if (confirm) set.mutate(confirm) }} disabled={set.isPending}>Turn off</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
