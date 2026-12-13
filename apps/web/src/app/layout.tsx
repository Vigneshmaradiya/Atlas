import type { Metadata } from 'next'
import localFont from 'next/font/local'
import type { ReactNode } from 'react'
import '@/index.css'

// Manrope (SIL OFL 1.1, licence beside the file), self-hosted: nothing is fetched from a CDN at run time. A variable font with real tabular figures.
const manrope = localFont({ src: '../fonts/Manrope-Variable.woff2', variable: '--font-manrope', weight: '200 800', display: 'swap' })

// eslint-disable-next-line react-refresh/only-export-components -- Next.js requires this export from the layout file
export const metadata: Metadata = {
  title: 'Atlas ERP',
  icons: { icon: [{ url: '/favicon.svg', type: 'image/svg+xml' }, { url: '/favicon.ico', sizes: '48x48' }], apple: '/apple-touch-icon.png' },
  other: { 'color-scheme': 'light dark' },
}

// Applies the saved or system theme before the first paint, so the page never flashes the wrong one. Keep in step with src/lib/theme.ts.
const THEME = `try{var t=localStorage.getItem('atlas-theme');if(t==='dark'||(t!=='light'&&matchMedia('(prefers-color-scheme: dark)').matches))document.documentElement.dataset.theme='dark'}catch(e){}`

export default function RootLayout({ children }: { children: ReactNode }) {
  return (
    <html lang="en" className={`${manrope.variable} overflow-x-clip`} suppressHydrationWarning>
      <head><script dangerouslySetInnerHTML={{ __html: THEME }} suppressHydrationWarning /></head>
      <body className="overflow-x-clip"><div id="root">{children}</div></body>
    </html>
  )
}
