import { retryRead } from '@/api/call'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { MotionConfig } from 'motion/react'
import { lazy, Suspense, useEffect } from 'react'
import { BrowserRouter, Navigate, Route, Routes, useLocation } from 'react-router'
import { useAuth } from '@/auth-context'
import { forgetReturnTo, rememberReturnTo } from '@/lib/return-to'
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
import { CrashGuard, NotFound, ShellGuard, SignIn, Splash } from '@/shell/Gate'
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
      <Route element={<ShellGuard><AppShell /></ShellGuard>}>
        <Route index element={<CrashGuard><Dashboard /></CrashGuard>} />
        {MODULES.filter((m) => hasModule(m.id)).flatMap((m) => m.routes).map(({ path, page: Page }) => (
          <Route key={path} path={path} element={<CrashGuard><Suspense fallback={<Splash />}><Page /></Suspense></CrashGuard>} />
        ))}
        <Route path="account" element={<CrashGuard><Account /></CrashGuard>} />
        <Route path="account/security" element={<CrashGuard><Security /></CrashGuard>} />
        <Route path="help" element={<CrashGuard><Help /></CrashGuard>} />
        <Route path="notifications" element={<CrashGuard><Notifications /></CrashGuard>} />
        <Route path="design" element={<CrashGuard><Suspense fallback={<Splash />}><DesignSystem /></Suspense></CrashGuard>} />
        <Route path="*" element={<NotFound />} />
      </Route>
    </Routes>
  )
}

function Authenticated() {
  const { user, loading, ended } = useAuth()
  const { pathname, search, hash } = useLocation()
  useEffect(() => { if (user) forgetReturnTo() }, [user]) // arrived: the remembered page has served its purpose
  const leaving = !loading && !user && (ended || pathname !== '/')
  useEffect(() => { if (leaving) rememberReturnTo(pathname + search + hash) }, [leaving, pathname, search, hash])
  if (loading) return <Splash />
  // Signed out away from the front page (an opened link, or a session that ended while working): sign in, then come back here.
  const leave = !user && (ended || pathname !== '/')
  if (leave) return <Navigate to="/sign-in" replace />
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
