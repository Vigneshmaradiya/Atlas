import { ClipboardList, FileText, Inbox as InboxIcon, ListChecks, Truck } from 'lucide-react'
import { lazy } from 'react'
import type { ModuleManifest } from '../types'

export const procurement: ModuleManifest = {
  id: 'procurement',
  nav: {
    label: 'Purchasing',
    space: 'buying',
    items: [
      { to: '/approvals', label: 'My inbox', icon: InboxIcon, permission: 'purchase_order.approve', keywords: 'approve approvals waiting review tasks' },
      { to: '/requisitions', label: 'Requisitions', icon: FileText, permission: 'requisition.read', keywords: 'purchase request pr need buy' },
      { to: '/purchase-orders', label: 'Purchase orders', icon: ClipboardList, permission: 'purchase_order.read', keywords: 'po buy order approve receive' },
      { to: '/suppliers', label: 'Suppliers', icon: Truck, permission: 'supplier.read', keywords: 'vendor' },
      { to: '/approval-policy', label: 'Approval policy', icon: ListChecks, permission: 'approval_policy.write', keywords: 'workflow thresholds steps approvers limits' },
    ],
  },
  routes: [
    { path: 'approvals', page: lazy(() => import('./pages/Inbox')) },
    { path: 'approval-policy', page: lazy(() => import('./pages/ApprovalPolicy')) },
    { path: 'requisitions', page: lazy(() => import('./pages/Requisitions')) },
    { path: 'requisitions/new', page: lazy(() => import('./pages/RequisitionForm')) },
    { path: 'requisitions/:id', page: lazy(() => import('./pages/RequisitionDetail')) },
    { path: 'requisitions/:id/edit', page: lazy(() => import('./pages/RequisitionForm')) },
    { path: 'purchase-orders', page: lazy(() => import('./pages/PurchaseOrders')) },
    { path: 'purchase-orders/new', page: lazy(() => import('./pages/PurchaseOrderForm')) },
    { path: 'purchase-orders/:id', page: lazy(() => import('./pages/PurchaseOrderDetail')) },
    { path: 'purchase-orders/:id/edit', page: lazy(() => import('./pages/PurchaseOrderForm')) },
    { path: 'suppliers/:id', page: lazy(() => import('./pages/SupplierDetail')) },
    { path: 'suppliers', page: lazy(() => import('./pages/Suppliers')) },
  ],
}
