import { BarChartBig } from 'lucide-react'
import { lazy } from 'react'
import type { ModuleManifest } from '../types'

export const reports: ModuleManifest = {
  id: 'reports',
  nav: {
    label: 'Reports',
    space: 'reports',
    items: [
      { to: '/reports', label: 'Reports', icon: BarChartBig, permission: 'report.read', keywords: 'analytics builder chart query pivot saved export dashboard' },
    ],
  },
  routes: [{ path: 'reports', page: lazy(() => import('./pages/Reports')) }],
}
