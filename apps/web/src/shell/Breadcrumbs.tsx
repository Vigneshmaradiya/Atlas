import { ChevronRight } from 'lucide-react'
import { Link, useLocation } from 'react-router'

const NAMES: Record<string, string> = {
  'purchase-orders': 'Purchase orders', suppliers: 'Suppliers', stock: 'Stock', warehouses: 'Warehouses',
  products: 'Products', 'unit-conversions': 'Unit conversions', companies: 'Companies', users: 'Users', modules: 'Modules', new: 'New', edit: 'Edit',
}
const isId = (s: string) => /^[0-9a-f]{8}-[0-9a-f]{4}-/.test(s)

/** Where you are, from the URL. Every ancestor is a link. */
export function Breadcrumbs() {
  const parts = useLocation().pathname.split('/').filter(Boolean)
  if (parts.length === 0) return null
  const crumbs = parts.map((p, i) => ({ to: '/' + parts.slice(0, i + 1).join('/'), label: isId(p) ? 'Record' : (NAMES[p] ?? p) }))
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
