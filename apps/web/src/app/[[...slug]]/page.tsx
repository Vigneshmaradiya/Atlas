import { ClientOnly } from './client'

// One optional catch-all: every URL renders the existing react-router app in the browser. Routes move to
// App Router files one screen at a time later (ADR 0018).
export default function Page() {
  return <ClientOnly />
}
