import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { BrowserRouter, NavLink, Outlet, Route, Routes } from 'react-router'
import { AuthProvider, useAuth, userManager } from '@/auth'
import { Button } from '@/components/ui/button'
import Callback from '@/pages/Callback'
import Companies from '@/pages/Companies'
import Dashboard from '@/pages/Dashboard'
import Products from '@/pages/Products'
import PurchaseOrderDetail from '@/pages/PurchaseOrderDetail'
import PurchaseOrderForm from '@/pages/PurchaseOrderForm'
import PurchaseOrders from '@/pages/PurchaseOrders'
import Stock from '@/pages/Stock'
import Suppliers from '@/pages/Suppliers'
import UnitConversions from '@/pages/UnitConversions'
import Warehouses from '@/pages/Warehouses'

const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } })

function Shell() {
  const { user, loading } = useAuth()
  if (loading) return <p className="p-8">Loading…</p>
  if (!user)
    return (
      <div className="p-8 space-y-4">
        <h1 className="text-2xl font-semibold">Atlas</h1>
        <Button onClick={() => userManager.signinRedirect()}>Sign in</Button>
      </div>
    )
  const link = ({ isActive }: { isActive: boolean }) => (isActive ? 'font-medium' : 'text-neutral-500 hover:text-neutral-900')
  return (
    <div className="min-h-screen">
      <header className="flex items-center gap-6 border-b px-6 py-3">
        <span className="font-semibold">Atlas</span>
        <nav className="flex gap-4 text-sm">
          <NavLink to="/" end className={link}>Dashboard</NavLink>
          <NavLink to="/companies" className={link}>Companies</NavLink>
          <NavLink to="/products" className={link}>Products</NavLink>
          <NavLink to="/suppliers" className={link}>Suppliers</NavLink>
          <NavLink to="/unit-conversions" className={link}>Unit conversions</NavLink>
          <NavLink to="/purchase-orders" className={link}>Purchase orders</NavLink>
          <NavLink to="/stock" className={link}>Stock</NavLink>
          <NavLink to="/warehouses" className={link}>Warehouses</NavLink>
        </nav>
        <div className="ml-auto flex items-center gap-3 text-sm text-neutral-600">
          {user.profile.email ?? user.profile.preferred_username}
          <Button variant="outline" size="sm" onClick={() => userManager.signoutRedirect()}>Sign out</Button>
        </div>
      </header>
      <main className="p-6"><Outlet /></main>
    </div>
  )
}

export default function App() {
  return (
    <QueryClientProvider client={queryClient}>
      <AuthProvider>
        <BrowserRouter>
          <Routes>
            <Route path="/callback" element={<Callback />} />
            <Route element={<Shell />}>
              <Route index element={<Dashboard />} />
              <Route path="companies" element={<Companies />} />
              <Route path="products" element={<Products />} />
              <Route path="suppliers" element={<Suppliers />} />
              <Route path="stock" element={<Stock />} />
              <Route path="unit-conversions" element={<UnitConversions />} />
              <Route path="purchase-orders" element={<PurchaseOrders />} />
              <Route path="purchase-orders/new" element={<PurchaseOrderForm />} />
              <Route path="purchase-orders/:id" element={<PurchaseOrderDetail />} />
              <Route path="purchase-orders/:id/edit" element={<PurchaseOrderForm />} />
              <Route path="warehouses" element={<Warehouses />} />
            </Route>
          </Routes>
        </BrowserRouter>
      </AuthProvider>
    </QueryClientProvider>
  )
}
