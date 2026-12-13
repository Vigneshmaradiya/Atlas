import { ChevronRight } from 'lucide-react'
import { skipToken, useQuery } from '@tanstack/react-query'
import { useEffect } from 'react'
import { Link, useLocation } from 'react-router'
import { useAuth } from '@/auth-context'
import { pushRecent } from '@/lib/recent'
import type { components } from '@/api/schema'

import { crumbsFor, isId } from '@/shell/crumbs'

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
  const crumbs = crumbsFor(path, recordName)
  return (
    <nav aria-label="Breadcrumb" className="min-w-0">
      <ol className="flex flex-wrap items-center gap-1 text-[0.8125rem] text-muted-foreground">
        <li><Link to="/" className="rounded-pill px-2 py-0.5 transition-colors hover:bg-card hover:text-foreground">Home</Link></li>
        {crumbs.map((c, i) => (
          <li key={c.to} className="flex min-w-0 items-center gap-1">
            <ChevronRight className="size-3.5 shrink-0 opacity-60" aria-hidden />
            {i === crumbs.length - 1 ? <span aria-current="page" className="truncate rounded-pill bg-card px-2.5 py-0.5 font-semibold text-foreground shadow-soft">{c.label}</span> : <Link to={c.to} className="truncate rounded-pill px-2 py-0.5 transition-colors hover:bg-card hover:text-foreground">{c.label}</Link>}
          </li>
        ))}
      </ol>
    </nav>
  )
}
