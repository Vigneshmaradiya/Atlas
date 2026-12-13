import { Blocks, Coins, Fingerprint, Building2, Handshake, Landmark, Download, Palette, FileUp, ListChecks, MailPlus, ShieldCheck, Sparkles, SlidersHorizontal, Users as UsersIcon, Webhook, Workflow } from 'lucide-react'
import { lazy } from 'react'
import type { ModuleManifest } from '../types'

export const administration: ModuleManifest = {
  id: 'administration',
  nav: {
    label: 'Administration',
    space: 'administration',
    items: [
      { to: '/setup', label: 'Setup', icon: ListChecks, permission: 'setup.run', keywords: 'wizard first run checklist onboarding organisation' },
      { to: '/organisation', label: 'Organisation', icon: Landmark, permission: 'organisation.manage', keywords: 'name address domain subdomain slug url custom join email domains sign-up' },
      { to: '/partners', space: ['administration', 'buying', 'selling'], label: 'Partners', icon: Handshake, permission: 'partner.read', keywords: 'connected companies suppliers customers invite network trading partner revoke' },
      { to: '/companies', label: 'Companies', icon: Building2, permission: 'company.read', keywords: 'legal entity' },
      { to: '/currencies', space: ['administration', 'accounting'], label: 'Currencies', icon: Coins, permission: 'currency.read', keywords: 'exchange rates base currency ecb convert iso 4217 foreign fx euro dollar' },
      { to: '/users', label: 'Users', icon: UsersIcon, permission: 'user.read', keywords: 'people accounts roles access admin invite' },
      { to: '/invitations', label: 'Invitations', icon: MailPlus, permission: 'invitation.write', keywords: 'invite email link join team' },
      { to: '/roles', label: 'Roles', icon: ShieldCheck, permission: 'role.read', keywords: 'permissions access custom' },
      { to: '/custom-fields', label: 'Custom fields', icon: SlidersHorizontal, permission: 'custom_field.write', keywords: 'extra attributes extensions' },
      { to: '/branding', label: 'Branding', icon: Palette, permission: 'branding.read', keywords: 'logo letterhead print pdf colour terms footer legal white label' },
      { to: '/workflows', label: 'Workflows', icon: Workflow, permission: 'workflow.read', keywords: 'approval approvers steps conditions rules sign-off segregation' },
      { to: '/webhooks', label: 'Webhooks', icon: Webhook, permission: 'webhook.manage', keywords: 'integration events notify callback api signed' },
      { to: '/data', label: 'Data export', icon: Download, keywords: 'csv download export backup extract' },
      { to: '/imports', label: 'Data import', icon: FileUp, permission: 'import.run', keywords: 'csv upload migrate load suppliers products customers accounts opening stock balances bom' },
      { to: '/ai', label: 'AI assistant', icon: Sparkles, permission: 'ai.settings', keywords: 'artificial intelligence model provider ask llm' },
      { to: '/audit-chain', label: 'Ledger integrity', icon: Fingerprint, permission: 'audit.read', keywords: 'audit hash chain tamper verify proof auditor head' },
      { to: '/modules', label: 'Modules', icon: Blocks, permission: 'module.write', keywords: 'enable disable switch apps features' },
    ],
  },
  routes: [
    { path: 'setup', page: lazy(() => import('./pages/Setup')) },
    { path: 'organisation', page: lazy(() => import('./pages/Organisation')) },
    { path: 'invitations', page: lazy(() => import('./pages/Invitations')) },
    { path: 'partners', page: lazy(() => import('./pages/Partners')) },
    { path: 'companies', page: lazy(() => import('./pages/Companies')) },
    { path: 'currencies', page: lazy(() => import('./pages/Currencies')) },
    { path: 'roles', page: lazy(() => import('./pages/Roles')) },
    { path: 'custom-fields', page: lazy(() => import('./pages/CustomFields')) },
    { path: 'branding', page: lazy(() => import('./pages/Branding')) },
    { path: 'workflows', page: lazy(() => import('./pages/Workflows')) },
    { path: 'webhooks', page: lazy(() => import('./pages/Webhooks')) },
    { path: 'imports', page: lazy(() => import('./pages/Imports')) },
    { path: 'data', page: lazy(() => import('./pages/Data')) },
    { path: 'ai', page: lazy(() => import('./pages/AiSettings')) },
    { path: 'audit-chain', page: lazy(() => import('./pages/AuditChain')) },
    { path: 'modules', page: lazy(() => import('./pages/Modules')) },
    { path: 'users', page: lazy(() => import('./pages/Users')) },
  ],
}
