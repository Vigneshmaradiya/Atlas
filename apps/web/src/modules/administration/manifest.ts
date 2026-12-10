import { Blocks, Building2, FileUp, ShieldCheck, Sparkles, SlidersHorizontal, Users as UsersIcon, Webhook } from 'lucide-react'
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
      { to: '/custom-fields', label: 'Custom fields', icon: SlidersHorizontal, permission: 'custom_field.write', keywords: 'extra attributes extensions' },
      { to: '/webhooks', label: 'Webhooks', icon: Webhook, permission: 'webhook.manage', keywords: 'integration events notify callback api signed' },
      { to: '/imports', label: 'Data import', icon: FileUp, permission: 'import.run', keywords: 'csv upload migrate load suppliers products customers' },
      { to: '/ai', label: 'AI assistant', icon: Sparkles, permission: 'ai.settings', keywords: 'artificial intelligence model provider ask llm' },
      { to: '/modules', label: 'Modules', icon: Blocks, permission: 'module.write', keywords: 'enable disable switch apps features' },
    ],
  },
  routes: [
    { path: 'companies', page: lazy(() => import('./pages/Companies')) },
    { path: 'roles', page: lazy(() => import('./pages/Roles')) },
    { path: 'custom-fields', page: lazy(() => import('./pages/CustomFields')) },
    { path: 'webhooks', page: lazy(() => import('./pages/Webhooks')) },
    { path: 'imports', page: lazy(() => import('./pages/Imports')) },
    { path: 'ai', page: lazy(() => import('./pages/AiSettings')) },
    { path: 'modules', page: lazy(() => import('./pages/Modules')) },
    { path: 'users', page: lazy(() => import('./pages/Users')) },
  ],
}
