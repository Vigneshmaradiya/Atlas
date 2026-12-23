import { retryRead } from '@/api/call'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { MotionConfig } from 'motion/react'
import { lazy, Suspense } from 'react'
import { BrowserRouter, Route, Routes } from 'react-router'
import { useAuth } from '@/auth-context'
import { AuthProvider } from '@/auth'
import AcceptInvite from '@/screens/AcceptInvite'
import PartnerAccept from '@/screens/PartnerAccept'
import ForgotPage from '@/screens/auth/ForgotPage'
import ResetPage from '@/screens/auth/ResetPage'
import JoinPage from '@/screens/auth/JoinPage'
import SignInPage from '@/screens/auth/SignInPage'
import SignupPage from '@/screens/auth/SignupPage'
import Docs from '@/screens/public/Docs'
import Product from '@/screens/public/Product'
import Roadmap from '@/screens/public/Roadmap'
import Dashboard from '@/screens/Dashboard'
import Notifications from '@/screens/Notifications'
import Account from '@/screens/Account'
import Help from '@/screens/Help'
import Security from '@/screens/Security'
import { MODULES } from '@/modules'
import { AppShell } from '@/shell/AppShell'
import { CrashGuard, NotFound, SignIn, Splash } from '@/shell/Gate'
import { MeProvider } from '@/shell/MeProvider'
import { useMe } from '@/shell/me'

const DesignSystem = lazy(() => import('@/screens/DesignSystem'))

const queryClient = new QueryClient({ defaultOptions: { queries: { retry: retryRead } } })

/** Routes of the modules this organisation has on. A switched-off module's address is simply not found. */
function AppRoutes() {
  const { hasModule, loading } = useMe()
  if (loading) return <Splash />
  return (
    <Routes>
      <Route element={<CrashGuard><AppShell /></CrashGuard>}>
        <Route index element={<CrashGuard><Dashboard /></CrashGuard>} />
        {MODULES.filter((m) => hasModule(m.id)).flatMap((m) => m.routes).map(({ path, page: Page }) => (
          <Route key={path} path={path} element={<Suspense fallback={<Splash />}><Page /></Suspense>} />
        ))}
        <Route path="account" element={<CrashGuard><Account /></CrashGuard>} />
        <Route path="account/security" element={<CrashGuard><Security /></CrashGuard>} />
        <Route path="help" element={<CrashGuard><Help /></CrashGuard>} />
        <Route path="notifications" element={<CrashGuard><Notifications /></CrashGuard>} />
        <Route path="design" element={<Suspense fallback={<Splash />}><DesignSystem /></Suspense>} />
        <Route path="*" element={<NotFound />} />
      </Route>
    </Routes>
  )
}

function Authenticated() {
  const { user, loading } = useAuth()
  if (loading) return <Splash />
  if (!user) return <SignIn />
  return (
    <MeProvider>
      <AppRoutes />
    </MeProvider>
  )
}

export default function App() {
  return (
    <MotionConfig reducedMotion="user"><QueryClientProvider client={queryClient}>
      <BrowserRouter>
        <Routes>
          <Route path="/accept-invite" element={<AcceptInvite />} />
          <Route path="/partner/accept" element={<AuthProvider><PartnerAccept /></AuthProvider>} />
          <Route path="/sign-in" element={<SignInPage />} />
          <Route path="/signup" element={<SignupPage />} />
          <Route path="/product" element={<Product />} />
          <Route path="/roadmap" element={<Roadmap />} />
          <Route path="/docs" element={<Docs />} />
          <Route path="/join" element={<JoinPage />} />
          <Route path="/forgot-password" element={<ForgotPage />} />
          <Route path="/reset-password" element={<ResetPage />} />
          <Route path="*" element={<AuthProvider><Authenticated /></AuthProvider>} />
        </Routes>
      </BrowserRouter>
    </QueryClientProvider></MotionConfig>
  )
}
