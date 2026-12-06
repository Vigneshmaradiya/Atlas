import { Boxes, Building2, ClipboardList, LayoutGrid, Package, Scale, Users as UsersIcon, Truck, Warehouse, type LucideIcon } from 'lucide-react'

export type NavItem = { to: string; label: string; icon: LucideIcon; permission?: string; keywords?: string }
export type NavGroup = { label: string; items: NavItem[] }

/** The application's map. An item shows only to users holding its permission (the API still enforces access). */
export const NAV: NavGroup[] = [
  { label: 'Overview', items: [{ to: '/', label: 'Home', icon: LayoutGrid, keywords: 'launchpad dashboard' }] },
  {
    label: 'Purchasing',
    items: [
      { to: '/purchase-orders', label: 'Purchase orders', icon: ClipboardList, permission: 'purchase_order.read', keywords: 'po buy order approve receive' },
      { to: '/suppliers', label: 'Suppliers', icon: Truck, permission: 'supplier.read', keywords: 'vendor' },
    ],
  },
  {
    label: 'Inventory',
    items: [
      { to: '/stock', label: 'Stock', icon: Boxes, permission: 'stock.read', keywords: 'balance movement ledger reorder low' },
      { to: '/warehouses', label: 'Warehouses', icon: Warehouse, permission: 'warehouse.read', keywords: 'location' },
    ],
  },
  {
    label: 'Master data',
    items: [
      { to: '/products', label: 'Products', icon: Package, permission: 'product.read', keywords: 'sku item material' },
      { to: '/unit-conversions', label: 'Unit conversions', icon: Scale, permission: 'product.read', keywords: 'uom unit measure' },
    ],
  },
  {
    label: 'Administration',
    items: [
      { to: '/companies', label: 'Companies', icon: Building2, permission: 'company.read', keywords: 'legal entity' },
      { to: '/users', label: 'Users', icon: UsersIcon, permission: 'user.read', keywords: 'people accounts roles access admin invite' },
    ],
  },
]

export const visibleNav = (can: (p: string) => boolean) =>
  NAV.map((g) => ({ ...g, items: g.items.filter((i) => !i.permission || can(i.permission)) })).filter((g) => g.items.length > 0)
