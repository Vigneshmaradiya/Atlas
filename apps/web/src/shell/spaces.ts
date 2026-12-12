import { BarChartBig, Factory, Landmark, PiggyBank, Settings, ShoppingCart, Truck, Warehouse, type LucideIcon } from 'lucide-react'
import { MODULES } from '../modules'
import type { NavItem, SpaceId } from '../modules/types'

// Pure and React-free on purpose: the e2e suite checks it directly (e2e/spaces.spec.ts) and the Roles and Users pages reuse it.

/**
 * A space is a named work area. Which apps it holds comes from the module manifests (each item's `space`); `works` lists the
 * permissions that mean "this person does work here". Read permissions are not listed: every built-in role may read nearly
 * everything, so reading alone must not put a buyer in Accounting (ADR 0049).
 *
 * The partner permissions (`partner.write`, `partner_message.send`) are deliberately in no list: buyers and sales clerks both hold them, so listing
 * them anywhere would put each role in the other's space. The Partners app is placed in Buying, Selling and Administration instead (ADR 0052).
 */
export type Space = { id: SpaceId; label: string; blurb: string; icon: LucideIcon; works: string[] }

export const SPACES: Space[] = [
  { id: 'buying', label: 'Buying', blurb: 'Requisitions, purchase orders, approvals and suppliers.', icon: Truck,
    works: ['purchase_order.write', 'purchase_order.approve', 'requisition.write', 'requisition.approve', 'supplier.write', 'approval_policy.write'] },
  { id: 'selling', label: 'Selling', blurb: 'Quotations, sales orders, deliveries and customers.', icon: ShoppingCart,
    works: ['customer.write', 'quotation.write', 'sales_order.write', 'sales_order.confirm'] },
  { id: 'warehouse', label: 'Warehouse', blurb: 'Stock, receiving, transfers, counts and reservations.', icon: Warehouse,
    works: ['goods_receipt.write', 'goods_receipt.reverse', 'reorder_level.write', 'warehouse.write', 'stock.transfer', 'stock.count', 'stock.post_count', 'stock.reserve', 'stock.issue'] },
  { id: 'accounting', label: 'Accounting', blurb: 'Journals, invoices, payments, periods and tax.', icon: Landmark,
    works: ['account.write', 'journal.write', 'journal.post', 'period.close', 'supplier_invoice.write', 'supplier_invoice.post', 'payment.write', 'payment.post', 'customer_invoice.post', 'receipt.post', 'posting_rule.write', 'tax_code.write'] },
  { id: 'production', label: 'Production', blurb: 'Bills of materials, production orders and shortages.', icon: Factory,
    works: ['bom.write', 'production_order.write', 'production_order.release', 'production_order.complete'] },
  { id: 'controlling', label: 'Controlling', blurb: 'Cost centres, budgets and variance.', icon: PiggyBank, works: ['cost_centre.write', 'budget.write'] },
  { id: 'reports', label: 'Reports', blurb: 'Build, save and pin reports.', icon: BarChartBig, works: ['report.write'] },
  { id: 'administration', label: 'Administration', blurb: 'Users, roles, modules, imports and settings.', icon: Settings,
    works: ['user.write', 'role.write', 'module.write', 'setup.run', 'invitation.write', 'company.write', 'custom_field.write', 'branding.write', 'workflow.write', 'webhook.manage', 'import.run', 'ai.settings'] },
]

export const spaceById = (id: string) => SPACES.find((s) => s.id === id)

/** One app (a nav item) with where it lives. */
export type App = { item: NavItem; group: string; moduleId: string; spaces: SpaceId[] }

export const APPS: App[] = MODULES.flatMap((m) =>
  m.nav.items.map((item) => ({ item, group: m.nav.label, moduleId: m.id, spaces: [item.space ?? m.nav.space].flat() })))

/** Why an app is not usable: the permission code the person lacks, or the organisation's switched-off module. */
export type Hidden = { app: App; why: 'permission' | 'module'; code?: string }

export type Access = { spaces: SpaceId[]; apps: App[]; hidden: Hidden[] }

/**
 * What a person with these permissions, in an organisation with these modules on, can reach. An app is usable when its module
 * is on and its permission is held. A space shows when it has a usable app AND the person does work there; someone who only
 * reads (a viewer) has no work anywhere, so for them every space with a readable app shows.
 */
export function accessFor(can: (permission: string) => boolean, hasModule: (id: string) => boolean): Access {
  const apps: App[] = []
  const hidden: Hidden[] = []
  for (const app of APPS) {
    if (!hasModule(app.moduleId)) hidden.push({ app, why: 'module' })
    else if (app.item.permission && !can(app.item.permission)) hidden.push({ app, why: 'permission', code: app.item.permission })
    else apps.push(app)
  }
  const reachable = SPACES.filter((s) => apps.some((a) => a.spaces.includes(s.id)))
  const working = reachable.filter((s) => s.works.some(can))
  return { spaces: (working.length > 0 ? working : reachable).map((s) => s.id), apps, hidden }
}

/** The apps of one space (or all of them) that the person may open, grouped by their module's menu section, in menu order. */
export function sectionsOf(space: SpaceId | 'all', apps: App[]) {
  const out: { label: string; items: NavItem[] }[] = []
  for (const a of apps.filter((x) => space === 'all' || x.spaces.includes(space))) {
    const g = out.find((s) => s.label === a.group) ?? out[out.push({ label: a.group, items: [] }) - 1]
    g.items.push(a.item)
  }
  return out
}

/** The app that owns an address, by longest path prefix, so /purchase-orders/123 belongs to Purchase orders. */
export function appFor(pathname: string, apps: App[]): App | undefined {
  return apps.filter((a) => pathname === a.item.to || pathname.startsWith(`${a.item.to}/`)).sort((a, b) => b.item.to.length - a.item.to.length)[0]
}
