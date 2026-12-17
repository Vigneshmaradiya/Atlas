import { BarChart3, FolderTree, Network, PiggyBank } from 'lucide-react'
import { lazy } from 'react'
import type { ModuleManifest } from '../types'

export const controlling: ModuleManifest = {
  id: 'controlling',
  nav: {
    label: 'Controlling',
    space: 'controlling',
    items: [
      { to: '/cost-centres', label: 'Cost centres', icon: FolderTree, permission: 'cost_centre.read', keywords: 'cost center hierarchy responsible' },
      { to: '/budgets', label: 'Budgets', icon: PiggyBank, permission: 'budget.read', keywords: 'plan annual version' },
      { to: '/budget-variance', label: 'Budget vs actual', icon: BarChart3, permission: 'budget.read', keywords: 'variance report overspend actual vs budget underspend' },
      { to: '/cost-centre-report', label: 'Cost centre report', icon: Network, permission: 'cost_centre.read', keywords: 'actuals roll-up costs' },
    ],
  },
  routes: [
    { path: 'cost-centres', page: lazy(() => import('./pages/CostCentres')) },
    { path: 'budgets', page: lazy(() => import('./pages/Budgets')) },
    { path: 'budget-variance', page: lazy(() => import('./pages/BudgetVariance')) },
    { path: 'cost-centre-report', page: lazy(() => import('./pages/CostCentreReport')) },
  ],
}
