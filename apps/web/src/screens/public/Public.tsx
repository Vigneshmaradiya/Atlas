import { useQuery } from '@tanstack/react-query'
import type { ReactNode } from 'react'
import { Link, NavLink, useNavigate } from 'react-router'
import { api } from '@/api/client'
import { beginSignIn } from '@/auth-client'
import '@/landing.css'
import { LogoMark } from '@/shell/Logo'
import { UnreachableBanner } from '@/shell/UnreachableBanner'
import { INSTALL_DOC, REPO } from '@/screens/auth/install'

/** Whether sign-up is open. Closed unless the server says open: while loading or failing we assume closed, so no button can lead nowhere. */
export function useSignup() {
  const navigate = useNavigate()
  const cfg = useQuery({ queryKey: ['signup-config'], retry: false, queryFn: async () => (await api.GET('/signup/config')).data ?? null })
  return { open: cfg.data?.open === true, start: () => navigate('/signup'), signIn: () => beginSignIn(navigate) }
}

const NAV = [{ to: '/product', label: 'Product' }, { to: '/roadmap', label: 'Roadmap' }, { to: '/docs', label: 'Docs' }]

/** The header of every public page: logo, the three pages, and one call to action. */
export function PublicHeader({ open, start }: { open: boolean; start: () => void }) {
  return (
    <>
    <UnreachableBanner />
    <header className="container nav">
      <Link className="mark" to="/"><LogoMark />Atlas</Link>
      <nav aria-label="Site"><ul>
        {NAV.map((n) => <li key={n.to}><NavLink to={n.to}>{n.label}</NavLink></li>)}
      </ul></nav>
      {open
        ? <button type="button" className="btn btn-glass nav-cta" onClick={start}>Get started free</button>
        : <a className="btn btn-glass nav-cta" href={INSTALL_DOC}>Run it yourself</a>}
    </header>
    </>
  )
}

export function PublicFooter() {
  return (
    <footer>
      <div className="container">
        <p>Atlas ERP is open source under the Apache-2.0 licence.</p>
        <p><Link to="/product">Product</Link> &middot; <Link to="/roadmap">Roadmap</Link> &middot; <Link to="/docs">Docs</Link> &middot; <a href={REPO}>Source</a> &middot; <a href={`${REPO}/blob/main/CONTRIBUTING.md`}>Contribute</a></p>
      </div>
    </footer>
  )
}

/** The frame of the inner pages: the dark stage with a title, then the content. Home builds its own stage. */
export function PublicPage({ title, lead, children }: { title: string; lead: string; children: ReactNode }) {
  const { open, start } = useSignup()
  return (
    <div className="landing">
      <div className="stage">
        <PublicHeader open={open} start={start} />
        <section className="hero container sub-hero">
          <h1>{title}</h1>
          <p className="lead">{lead}</p>
        </section>
      </div>
      <main className="sub-main">{children}</main>
      <PublicFooter />
    </div>
  )
}

export const StatusChip = ({ status }: { status: 'Working' | 'Foundation' | 'Planned' }) =>
  <span className={`chip ${status === 'Working' ? 'is-live' : status === 'Foundation' ? 'is-found' : 'is-next'}`}>{status}</span>

