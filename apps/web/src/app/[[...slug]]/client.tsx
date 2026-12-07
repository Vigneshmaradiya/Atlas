'use client'

import dynamic from 'next/dynamic'

// Sign-in (oidc-client-ts), localStorage and window are browser-only, so the app never renders on the server.
const App = dynamic(() => import('@/App'), { ssr: false })

export function ClientOnly() {
  return <App />
}
