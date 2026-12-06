import { Blocks, Building2, ShieldCheck, Users as UsersIcon } from 'lucide-react'
import { lazy } from 'react'
import type { ModuleManifest } from '../types'

export const administration: ModuleManifest = {
  id: 'administration',
  nav: {
    label: 'Administration',
    items: [
      { to: '/companies', label: 'Companies', icon: Building2, permission: 'company.read', keywords: 'legal entity' },
      { to: '/users', label: 'Users', icon: UsersIcon, permission: 'user.read', keywords: 'people accounts roles access admin invite' },
      { to: '/roles', label: 'Roles', icon: ShieldCheck, permission: 'role.read', keywords: 'permissions access custom' },
      { to: '/modules', label: 'Modules', icon: Blocks, permission: 'module.write', keywords: 'enable disable switch apps features' },
    ],
  },
  routes: [
    { path: 'companies', page: lazy(() => import('./pages/Companies')) },
    { path: 'roles', page: lazy(() => import('./pages/Roles')) },
    { path: 'modules', page: lazy(() => import('./pages/Modules')) },
    { path: 'users', page: lazy(() => import('./pages/Users')) },
  ],
}
