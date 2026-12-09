import { Package, Scale, Users } from 'lucide-react'
import { lazy } from 'react'
import type { ModuleManifest } from '../types'

export const masterData: ModuleManifest = {
  id: 'master-data',
  nav: {
    label: 'Master data',
    items: [
      { to: '/products', label: 'Products', icon: Package, permission: 'product.read', keywords: 'sku item material' },
      { to: '/customers', label: 'Customers', icon: Users, permission: 'customer.read', keywords: 'client buyer credit limit payment terms' },
      { to: '/unit-conversions', label: 'Unit conversions', icon: Scale, permission: 'product.read', keywords: 'uom unit measure' },
    ],
  },
  routes: [
    { path: 'products', page: lazy(() => import('./pages/Products')) },
    { path: 'products/:id', page: lazy(() => import('./pages/ProductDetail')) },
    { path: 'customers', page: lazy(() => import('./pages/Customers')) },
    { path: 'unit-conversions', page: lazy(() => import('./pages/UnitConversions')) },
  ],
}
