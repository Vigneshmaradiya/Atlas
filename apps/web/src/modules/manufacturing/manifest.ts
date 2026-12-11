import { AlertTriangle, Factory, Layers } from 'lucide-react'
import { lazy } from 'react'
import type { ModuleManifest } from '../types'

export const manufacturing: ModuleManifest = {
  id: 'manufacturing',
  nav: {
    label: 'Manufacturing',
    space: 'production',
    items: [
      { to: '/production-orders', label: 'Production orders', icon: Factory, permission: 'production_order.read', keywords: 'manufacture make release complete backflush work order' },
      { to: '/boms', label: 'Bills of materials', icon: Layers, permission: 'bom.read', keywords: 'bom recipe components scrap version' },
      { to: '/production-shortages', label: 'Component shortages', icon: AlertTriangle, permission: 'production_order.read', keywords: 'missing materials short' },
    ],
  },
  routes: [
    { path: 'production-orders', page: lazy(() => import('./pages/ProductionOrders')) },
    { path: 'production-orders/:id', page: lazy(() => import('./pages/ProductionOrderDetail')) },
    { path: 'boms', page: lazy(() => import('./pages/Boms')) },
    { path: 'production-shortages', page: lazy(() => import('./pages/ProductionShortages')) },
  ],
}
