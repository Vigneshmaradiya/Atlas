import { ArrowLeftRight, BookOpen, Boxes, ClipboardCheck, Coins, LayoutDashboard, Lock, Warehouse } from 'lucide-react'
import { lazy } from 'react'
import type { ModuleManifest } from '../types'

export const inventory: ModuleManifest = {
  id: 'inventory',
  nav: {
    label: 'Inventory',
    space: 'warehouse',
    items: [
      { to: '/stock', label: 'Stock', icon: Boxes, permission: 'stock.read', keywords: 'balance movement ledger reorder low' },
      { to: '/stock-transfers', label: 'Transfers', icon: ArrowLeftRight, permission: 'stock.read', keywords: 'move stock between warehouses' },
      { to: '/stock-counts', label: 'Counts', icon: ClipboardCheck, permission: 'stock.read', keywords: 'physical inventory cycle count adjustment variance' },
      { to: '/stock-reservations', label: 'Reservations', icon: Lock, permission: 'stock.read', keywords: 'reserve set aside issue allocate' },
      { to: '/stock-overview', label: 'Warehouse overview', icon: LayoutDashboard, permission: 'stock.read', keywords: 'warehouse summary on hand reserved available reorder' },
      { to: '/stock-ledger', label: 'Movement ledger', icon: BookOpen, permission: 'stock.read', keywords: 'movement history running balance export csv' },
      { to: '/stock-valuation', space: ['warehouse', 'accounting'], label: 'Valuation', icon: Coins, permission: 'valuation.read', keywords: 'inventory value average cost moving average reconcile ledger' },
      { to: '/warehouses', label: 'Warehouses', icon: Warehouse, permission: 'warehouse.read', keywords: 'location' },
    ],
  },
  routes: [
    { path: 'stock', page: lazy(() => import('./pages/Stock')) },
    { path: 'stock-transfers', page: lazy(() => import('./pages/StockTransfers')) },
    { path: 'stock-transfers/new', page: lazy(() => import('./pages/StockTransferForm')) },
    { path: 'stock-transfers/:id', page: lazy(() => import('./pages/StockTransferDetail')) },
    { path: 'stock-counts', page: lazy(() => import('./pages/StockCounts')) },
    { path: 'stock-counts/new', page: lazy(() => import('./pages/StockCountForm')) },
    { path: 'stock-counts/:id', page: lazy(() => import('./pages/StockCountDetail')) },
    { path: 'stock-reservations', page: lazy(() => import('./pages/StockReservations')) },
    { path: 'stock-overview', page: lazy(() => import('./pages/StockOverview')) },
    { path: 'stock-ledger', page: lazy(() => import('./pages/StockLedger')) },
    { path: 'stock-valuation', page: lazy(() => import('./pages/StockValuation')) },
    { path: 'warehouses', page: lazy(() => import('./pages/Warehouses')) },
  ],
}
