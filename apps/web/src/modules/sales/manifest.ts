import { FileSignature, PackageCheck, ShoppingCart } from 'lucide-react'
import { lazy } from 'react'
import type { ModuleManifest } from '../types'

export const sales: ModuleManifest = {
  id: 'sales',
  nav: {
    label: 'Sales',
    space: 'selling',
    items: [
      { to: '/quotations', label: 'Quotations', icon: FileSignature, permission: 'quotation.read', keywords: 'quote offer customer' },
      { to: '/sales-orders', label: 'Sales orders', icon: ShoppingCart, permission: 'sales_order.read', keywords: 'so customer order confirm credit' },
      { to: '/deliveries', space: ['selling', 'warehouse'], label: 'Deliveries', icon: PackageCheck, permission: 'delivery.read', keywords: 'goods issue ship dispatch' },
    ],
  },
  routes: [
    { path: 'quotations', page: lazy(() => import('./pages/Quotations')) },
    { path: 'quotations/new', page: lazy(() => import('./pages/QuotationForm')) },
    { path: 'quotations/:id', page: lazy(() => import('./pages/QuotationDetail')) },
    { path: 'quotations/:id/edit', page: lazy(() => import('./pages/QuotationForm')) },
    { path: 'sales-orders', page: lazy(() => import('./pages/SalesOrders')) },
    { path: 'sales-orders/new', page: lazy(() => import('./pages/SalesOrderForm')) },
    { path: 'sales-orders/:id', page: lazy(() => import('./pages/SalesOrderDetail')) },
    { path: 'sales-orders/:id/edit', page: lazy(() => import('./pages/SalesOrderForm')) },
    { path: 'deliveries', page: lazy(() => import('./pages/Deliveries')) },
    { path: 'deliveries/:id', page: lazy(() => import('./pages/DeliveryDetail')) },
  ],
}
