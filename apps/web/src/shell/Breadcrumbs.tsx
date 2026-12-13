import { ChevronRight } from 'lucide-react'
import { skipToken, useQuery } from '@tanstack/react-query'
import { useEffect } from 'react'
import { Link, useLocation } from 'react-router'
import { useAuth } from '@/auth-context'
import { pushRecent } from '@/lib/recent'
import type { components } from '@/api/schema'

const NAMES: Record<string, string> = {
  design: 'Design system', help: 'Help', 'purchase-orders': 'Purchase orders', suppliers: 'Suppliers', stock: 'Stock', warehouses: 'Warehouses',
  products: 'Products', 'unit-conversions': 'Unit conversions', companies: 'Companies', users: 'Users', roles: 'Roles', 'custom-fields': 'Custom fields', webhooks: 'Webhooks', workflows: 'Workflows', modules: 'Modules', 'audit-chain': 'Ledger integrity', approvals: 'My inbox', 'approval-policy': 'Approval policy', new: 'New', edit: 'Edit',
}
const isId = (s: string) => /^[0-9a-f]{8}-[0-9a-f]{4}-/.test(s)

/** Where you are, from the URL. Every ancestor is a link. */
export function Breadcrumbs() {
  const parts = useLocation().pathname.split('/').filter(Boolean)
  // A record's crumb shows its number or name once its page has loaded it; this only watches the cache, it never fetches.
  const id = isId(parts[1] ?? '') ? parts[1] : ''
  const order = useQuery<components['schemas']['PurchaseOrder']>({ queryKey: ['purchase-order', parts[0] === 'purchase-orders' ? id : ''], queryFn: skipToken })
  const supplier = useQuery<components['schemas']['Supplier']>({ queryKey: ['supplier', parts[0] === 'suppliers' ? id : ''], queryFn: skipToken })
  const product = useQuery<components['schemas']['Product']>({ queryKey: ['product', parts[0] === 'products' ? id : ''], queryFn: skipToken })
  const sub = useAuth().user?.profile.sub
  const recordName = parts[0] === 'purchase-orders' ? order.data?.number : parts[0] === 'suppliers' ? supplier.data?.name : parts[0] === 'products' ? product.data?.name : undefined
  // Remember the record once it has loaded, for the Recently opened list on Home (a record page is /<list>/<id> and nothing deeper).
  const kind = ({ 'purchase-orders': 'Order', suppliers: 'Supplier', products: 'Product' } as const)[parts[0] as 'suppliers']
  const path = '/' + parts.join('/')
  useEffect(() => {
    if (sub && kind && id && parts.length === 2 && recordName) pushRecent(sub, { to: path, label: recordName, kind })
  }, [sub, kind, id, parts.length, recordName, path])
  if (parts.length === 0) return null
  const crumbs = parts.map((p, i) => ({ to: '/' + parts.slice(0, i + 1).join('/'), label: isId(p) ? (recordName ?? 'Record') : (NAMES[p] ?? p) }))
  return (
    <nav aria-label="Breadcrumb" className="min-w-0">
      <ol className="flex items-center gap-1 text-sm text-muted-foreground">
        <li><Link to="/" className="hover:text-foreground">Home</Link></li>
        {crumbs.map((c, i) => (
          <li key={c.to} className="flex min-w-0 items-center gap-1">
            <ChevronRight className="size-3.5 shrink-0" aria-hidden />
            {i === crumbs.length - 1 ? <span aria-current="page" className="truncate font-medium text-foreground">{c.label}</span> : <Link to={c.to} className="truncate hover:text-foreground">{c.label}</Link>}
          </li>
        ))}
      </ol>
    </nav>
  )
}
