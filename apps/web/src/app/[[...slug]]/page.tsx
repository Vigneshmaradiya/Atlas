import { ClientOnly } from './client'

// Only the static export (ATLAS_STATIC_EXPORT=1) reads this: one page, out/index.html, and Pages serves it for every URL.
export function generateStaticParams() {
  return [{ slug: [] }]
}

// One optional catch-all: every URL renders the existing react-router app in the browser. Routes move to
// App Router files one screen at a time later (ADR 0010).
export default function Page() {
  return <ClientOnly />
}
