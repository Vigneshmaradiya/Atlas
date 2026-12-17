import { ArrowLeft, ChevronRight } from 'lucide-react'
import { skipToken, useQuery } from '@tanstack/react-query'
import { useEffect } from 'react'
import { Link, useLocation, useNavigate } from 'react-router'
import { useAuth } from '@/auth-context'
import { pushRecent } from '@/lib/recent'
import { cn } from '@/lib/utils'
import type { components } from '@/api/schema'

import { crumbsFor, isId } from '@/shell/crumbs'

/** Where you are, from the URL. Every ancestor is a link. */
export function Breadcrumbs() {
  const parts = useLocation().pathname.split('/').filter(Boolean)
  const navigate = useNavigate()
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
    <nav aria-label="Breadcrumb" className="flex min-w-0 items-center gap-2">
      {/* Back goes to the page you came from (browser history), or one level up when this page was opened directly. */}
      <button type="button" aria-label="Go back" onClick={() => (window.history.state?.idx > 0 ? navigate(-1) : navigate(crumbs.length > 1 ? crumbs[crumbs.length - 2].to : '/'))}
        className="inline-flex size-9 shrink-0 items-center justify-center rounded-full bg-card text-foreground shadow-soft ring-1 ring-border/70 transition-colors hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"><ArrowLeft className="size-4" aria-hidden /></button>
      <ol className="flex min-w-0 flex-wrap items-center gap-1 text-[0.8125rem] text-muted-foreground">
        <li className="max-sm:hidden"><Link to="/" className="rounded-pill px-2 py-0.5 transition-colors hover:bg-card hover:text-foreground">Home</Link></li>
        {crumbs.map((c, i) => (
          <li key={c.to} className={cn('flex min-w-0 items-center gap-1', i < crumbs.length - 1 && 'max-sm:hidden')}>
            <ChevronRight className="size-3.5 shrink-0 opacity-60 max-sm:hidden" aria-hidden />
            {i === crumbs.length - 1 ? <span aria-current="page" className="truncate rounded-pill bg-card px-2.5 py-0.5 font-semibold text-foreground shadow-soft">{c.label}</span> : <Link to={c.to} className="truncate rounded-pill px-2 py-0.5 transition-colors hover:bg-card hover:text-foreground">{c.label}</Link>}
          </li>
        ))}
      </ol>
    </nav>
  )
}
