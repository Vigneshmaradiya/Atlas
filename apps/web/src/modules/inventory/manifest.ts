import { Boxes, Warehouse } from 'lucide-react'
import { lazy } from 'react'
import type { ModuleManifest } from '../types'

export const inventory: ModuleManifest = {
  id: 'inventory',
  nav: {
    label: 'Inventory',
    items: [
      { to: '/stock', label: 'Stock', icon: Boxes, permission: 'stock.read', keywords: 'balance movement ledger reorder low' },
      { to: '/warehouses', label: 'Warehouses', icon: Warehouse, permission: 'warehouse.read', keywords: 'location' },
    ],
  },
  routes: [
    { path: 'stock', page: lazy(() => import('./pages/Stock')) },
    { path: 'warehouses', page: lazy(() => import('./pages/Warehouses')) },
  ],
}
