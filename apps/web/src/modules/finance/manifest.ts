import { BookOpen, CalendarRange, ListTree, Scale } from 'lucide-react'
import { lazy } from 'react'
import type { ModuleManifest } from '../types'

export const finance: ModuleManifest = {
  id: 'finance',
  nav: {
    label: 'Finance',
    items: [
      { to: '/journal-entries', label: 'Journal entries', icon: BookOpen, permission: 'finance.read', keywords: 'ledger post debit credit reversal' },
      { to: '/accounts', label: 'Accounts', icon: ListTree, permission: 'finance.read', keywords: 'chart of accounts gl' },
      { to: '/fiscal-periods', label: 'Periods', icon: CalendarRange, permission: 'finance.read', keywords: 'fiscal period close reopen' },
      { to: '/trial-balance', label: 'Trial balance', icon: Scale, permission: 'finance.read', keywords: 'balances totals report' },
    ],
  },
  routes: [
    { path: 'journal-entries', page: lazy(() => import('./pages/Journals')) },
    { path: 'journal-entries/new', page: lazy(() => import('./pages/JournalForm')) },
    { path: 'journal-entries/:id', page: lazy(() => import('./pages/JournalDetail')) },
    { path: 'accounts', page: lazy(() => import('./pages/Accounts')) },
    { path: 'fiscal-periods', page: lazy(() => import('./pages/Periods')) },
    { path: 'trial-balance', page: lazy(() => import('./pages/TrialBalance')) },
  ],
}
