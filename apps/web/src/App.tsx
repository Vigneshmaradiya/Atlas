import { retryRead } from '@/api/call'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { BrowserRouter, Route, Routes } from 'react-router'
import { AuthProvider, useAuth } from '@/auth'
import Callback from '@/pages/Callback'
import Companies from '@/pages/Companies'
import Users from '@/pages/Users'
import Dashboard from '@/pages/Dashboard'
import Products from '@/pages/Products'
import PurchaseOrderDetail from '@/pages/PurchaseOrderDetail'
import PurchaseOrderForm from '@/pages/PurchaseOrderForm'
import PurchaseOrders from '@/pages/PurchaseOrders'
import Stock from '@/pages/Stock'
import Suppliers from '@/pages/Suppliers'
import UnitConversions from '@/pages/UnitConversions'
import Warehouses from '@/pages/Warehouses'
import { AppShell } from '@/shell/AppShell'
import { CrashGuard, NotFound, SignIn, Splash } from '@/shell/Gate'
import { MeProvider } from '@/shell/MeProvider'

const queryClient = new QueryClient({ defaultOptions: { queries: { retry: retryRead } } })

function Authenticated() {
  const { user, loading } = useAuth()
  if (loading) return <Splash />
  if (!user) return <SignIn />
  return (
    <MeProvider>
      <Routes>
        <Route element={<CrashGuard><AppShell /></CrashGuard>}>
          <Route index element={<CrashGuard><Dashboard /></CrashGuard>} />
          <Route path="companies" element={<Companies />} />
          <Route path="users" element={<Users />} />
          <Route path="warehouses" element={<Warehouses />} />
          <Route path="suppliers" element={<Suppliers />} />
          <Route path="products" element={<Products />} />
          <Route path="unit-conversions" element={<UnitConversions />} />
          <Route path="stock" element={<Stock />} />
          <Route path="purchase-orders" element={<PurchaseOrders />} />
          <Route path="purchase-orders/new" element={<PurchaseOrderForm />} />
          <Route path="purchase-orders/:id" element={<PurchaseOrderDetail />} />
          <Route path="purchase-orders/:id/edit" element={<PurchaseOrderForm />} />
          <Route path="*" element={<NotFound />} />
        </Route>
      </Routes>
    </MeProvider>
  )
}

export default function App() {
  return (
    <QueryClientProvider client={queryClient}>
      <BrowserRouter>
        <Routes>
          <Route path="/callback" element={<Callback />} />
          <Route path="*" element={<AuthProvider><Authenticated /></AuthProvider>} />
        </Routes>
      </BrowserRouter>
    </QueryClientProvider>
  )
}
