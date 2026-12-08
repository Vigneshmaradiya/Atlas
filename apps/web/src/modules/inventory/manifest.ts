import { ArrowLeftRight, Boxes, Warehouse } from 'lucide-react'
import { lazy } from 'react'
import type { ModuleManifest } from '../types'

export const inventory: ModuleManifest = {
  id: 'inventory',
  nav: {
    label: 'Inventory',
    items: [
      { to: '/stock', label: 'Stock', icon: Boxes, permission: 'stock.read', keywords: 'balance movement ledger reorder low' },
      { to: '/stock-transfers', label: 'Transfers', icon: ArrowLeftRight, permission: 'stock.read', keywords: 'move stock between warehouses' },
      { to: '/warehouses', label: 'Warehouses', icon: Warehouse, permission: 'warehouse.read', keywords: 'location' },
    ],
  },
  routes: [
    { path: 'stock', page: lazy(() => import('./pages/Stock')) },
    { path: 'stock-transfers', page: lazy(() => import('./pages/StockTransfers')) },
    { path: 'stock-transfers/new', page: lazy(() => import('./pages/StockTransferForm')) },
    { path: 'stock-transfers/:id', page: lazy(() => import('./pages/StockTransferDetail')) },
    { path: 'warehouses', page: lazy(() => import('./pages/Warehouses')) },
  ],
}
