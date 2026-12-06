import { Building2, Users as UsersIcon } from 'lucide-react'
import { lazy } from 'react'
import type { ModuleManifest } from '../types'

export const administration: ModuleManifest = {
  id: 'administration',
  nav: {
    label: 'Administration',
    items: [
      { to: '/companies', label: 'Companies', icon: Building2, permission: 'company.read', keywords: 'legal entity' },
      { to: '/users', label: 'Users', icon: UsersIcon, permission: 'user.read', keywords: 'people accounts roles access admin invite' },
    ],
  },
  routes: [
    { path: 'companies', page: lazy(() => import('./pages/Companies')) },
    { path: 'users', page: lazy(() => import('./pages/Users')) },
  ],
}
