import { ClipboardList, Truck } from 'lucide-react'
import { lazy } from 'react'
import type { ModuleManifest } from '../types'

export const procurement: ModuleManifest = {
  id: 'procurement',
  nav: {
    label: 'Purchasing',
    items: [
      { to: '/purchase-orders', label: 'Purchase orders', icon: ClipboardList, permission: 'purchase_order.read', keywords: 'po buy order approve receive' },
      { to: '/suppliers', label: 'Suppliers', icon: Truck, permission: 'supplier.read', keywords: 'vendor' },
    ],
  },
  routes: [
    { path: 'purchase-orders', page: lazy(() => import('./pages/PurchaseOrders')) },
    { path: 'purchase-orders/new', page: lazy(() => import('./pages/PurchaseOrderForm')) },
    { path: 'purchase-orders/:id', page: lazy(() => import('./pages/PurchaseOrderDetail')) },
    { path: 'purchase-orders/:id/edit', page: lazy(() => import('./pages/PurchaseOrderForm')) },
    { path: 'suppliers/:id', page: lazy(() => import('./pages/SupplierDetail')) },
    { path: 'suppliers', page: lazy(() => import('./pages/Suppliers')) },
  ],
}
