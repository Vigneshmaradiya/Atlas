import { Component, type ErrorInfo, type ReactNode } from 'react'
import { Link } from 'react-router'
import { Button } from '@/components/ui/button'
import { userManager } from '@/auth'
import { Brand } from '@/shell/Brand'

/** Full-screen loading while the session is checked. */
export function Splash() {
  return <div className="grid h-dvh place-items-center bg-sidebar text-sidebar-foreground" role="status" aria-label="Loading"><div className="animate-pulse"><Brand /></div></div>
}

/** The signed-out screen. */
export function SignIn() {
  return (
    <div className="grid min-h-dvh md:grid-cols-[1.1fr_1fr]">
      <div className="relative hidden flex-col justify-between bg-sidebar p-12 text-sidebar-foreground md:flex">
        <Brand />
        <div className="space-y-4">
          <p className="font-display text-5xl leading-[1.05] tracking-tight text-balance">Every order, receipt and movement, on the record.</p>
          <p className="max-w-md text-sm text-sidebar-foreground/75">Procurement and inventory with approvals, an append-only stock ledger and a complete audit trail, kept apart for every organisation.</p>
        </div>
        <p className="text-xs text-sidebar-foreground/70">Atlas ERP</p>
      </div>
      <div className="grid place-items-center p-8">
        <div className="w-full max-w-sm space-y-6">
          <div className="space-y-2"><h1 className="font-display text-4xl tracking-tight">Welcome back</h1><p className="text-sm text-muted-foreground">Sign in with your organisation account to continue.</p></div>
          <Button size="lg" className="w-full" onClick={() => void userManager.signinRedirect()}>Sign in</Button>
        </div>
      </div>
    </div>
  )
}

export function NotFound() {
  return (
    <div className="mx-auto max-w-md space-y-3 py-20 text-center">
      <p className="font-display text-6xl">404</p>
      <p className="font-medium">This page does not exist.</p>
      <p className="text-sm text-muted-foreground">It may have moved, or the address is mistyped.</p>
      <Button render={<Link to="/" />} variant="outline">Back to Home</Button>
    </div>
  )
}

/** Catches a crash in a page so the shell stays usable. */
export class CrashGuard extends Component<{ children: ReactNode }, { error?: Error }> {
  state: { error?: Error } = {}
  static getDerivedStateFromError(error: Error) { return { error } }
  componentDidCatch(error: Error, info: ErrorInfo) { console.error(error, info.componentStack) }
  render() {
    if (!this.state.error) return this.props.children
    return (
      <div role="alert" className="mx-auto max-w-md space-y-3 py-20 text-center">
        <p className="font-display text-3xl">Something went wrong</p>
        <p className="text-sm text-muted-foreground">The page hit an unexpected problem. Your data is safe; nothing was changed by this error.</p>
        <Button onClick={() => { this.setState({ error: undefined }); location.assign('/') }}>Reload</Button>
      </div>
    )
  }
}
