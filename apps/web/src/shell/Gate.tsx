import { Component, type ErrorInfo, type ReactNode } from 'react'
import { Link, useLocation } from 'react-router'
import { ApiFailure } from '@/api/call'
import { ErrorReference } from '@/components/error-reference'
import { Button } from '@/components/ui/button'
import { Brand } from '@/shell/Brand'

/** Full-screen loading while the session is checked. */
export function Splash() {
  return <div className="grid h-dvh place-items-center bg-sidebar text-sidebar-foreground" role="status" aria-label="Loading"><div className="animate-pulse"><Brand /></div></div>
}

/** The signed-out screen. */
export { default as SignIn } from '@/screens/Landing'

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

/** A page's code could not be fetched: the browser still runs the old build while the server already has a new one (after a deploy), or the connection dropped. */
const isChunkFailure = (e: Error) => /dynamically imported module|Importing a module script failed|ChunkLoadError/i.test(`${e.name} ${e.message}`)

/** Catches a crash in a page so the shell stays usable. It starts again on every navigation, so leaving a crashed page opens the next one. */
export function CrashGuard({ children }: { children: ReactNode }) {
  return <ShellGuard key={useLocation().pathname}>{children}</ShellGuard>
}

/** The same guard without the restart, for the shell around the pages (it must not remount on every navigation). */
export class ShellGuard extends Component<{ children: ReactNode }, { error?: Error }> {
  state: { error?: Error } = {}
  static getDerivedStateFromError(error: Error) { return { error } }
  componentDidCatch(error: Error, info: ErrorInfo) { console.error(error, info.componentStack) }
  render() {
    const { error } = this.state
    if (!error) return this.props.children
    if (isChunkFailure(error)) {
      return (
        <div role="alert" className="mx-auto max-w-md space-y-3 py-20 text-center">
          <p className="font-display text-3xl">Atlas has been updated</p>
          <p className="text-sm text-muted-foreground">This page needs the new version. Reload to continue; anything you had not saved on this page is lost.</p>
          <Button onClick={() => location.reload()}>Reload</Button>
        </div>
      )
    }
    return (
      <div role="alert" className="mx-auto max-w-md space-y-3 py-20 text-center">
        <p className="font-display text-3xl">Something went wrong</p>
        <p className="text-sm text-muted-foreground">The page hit an unexpected problem. Your data is safe; nothing was changed by this error.</p>
        <ErrorReference id={error instanceof ApiFailure ? error.requestId : undefined} className="flex flex-wrap items-center justify-center gap-2 text-xs text-muted-foreground" />
        <div className="flex justify-center gap-2">
          <Button variant="outline" onClick={() => location.reload()}>Try again</Button>
          <Button onClick={() => { this.setState({ error: undefined }); location.assign('/') }}>Back to Home</Button>
        </div>
      </div>
    )
  }
}
