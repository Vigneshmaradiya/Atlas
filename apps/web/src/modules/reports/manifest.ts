import { BarChartBig, BookOpen, LayoutDashboard, Sparkles } from 'lucide-react'
import { lazy } from 'react'
import type { ModuleManifest } from '../types'

export const reports: ModuleManifest = {
  id: 'reports',
  nav: {
    label: 'Reports',
    space: 'reports',
    items: [
      { to: '/ask', label: 'Ask Atlas', icon: Sparkles, permission: 'report.read', keywords: 'ai assistant question chat analyst answer' },
      { to: '/dashboards', label: 'Dashboards', icon: LayoutDashboard, permission: 'report.read', keywords: 'home tiles pinned answers share' },
      { to: '/glossary', label: 'Glossary', icon: BookOpen, permission: 'glossary.read', keywords: 'definitions terms metrics company vocabulary ask atlas context' },
      { to: '/reports', label: 'Reports', icon: BarChartBig, permission: 'report.read', keywords: 'analytics builder chart query pivot saved export dashboard' },
    ],
  },
  routes: [{ path: 'glossary', page: lazy(() => import('./pages/Glossary')) }, { path: 'dashboards', page: lazy(() => import('./pages/Dashboards')) }, { path: 'ask', page: lazy(() => import('../ask/pages/Ask')) }, { path: 'reports', page: lazy(() => import('./pages/Reports')) }],
}
