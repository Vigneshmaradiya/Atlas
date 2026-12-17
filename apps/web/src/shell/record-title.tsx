import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from 'react'
import { useLocation } from 'react-router'
import { isId } from '@/shell/crumbs'

const Ctx = createContext<{ names: Record<string, string>; set: (id: string, label: string) => void }>({ names: {}, set: () => {} })

/** Remembers the names of records seen this visit, so a breadcrumb can end with "PO-000104" or "Steel Co" on every record page, and on its edit page. */
export function RecordTitleProvider({ children }: { children: ReactNode }) {
  const [names, setNames] = useState<Record<string, string>>({})
  const set = useCallback((id: string, label: string) => setNames((n) => (n[id] === label ? n : { ...n, [id]: label })), [])
  const value = useMemo(() => ({ names, set }), [names, set])
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>
}

/** The name of the record whose id is in the current address (the second segment), or undefined until a record page has reported it. */
export function useCurrentRecordTitle(): string | undefined {
  const { names } = useContext(Ctx)
  const id = useLocation().pathname.split('/').filter(Boolean)[1] ?? ''
  return isId(id) ? names[id] : undefined
}

/** A record page calls this with its number or name (RecordHeader does it for every page that uses it). */
export function useRecordTitle(label: string | undefined) {
  const { set } = useContext(Ctx)
  const id = useLocation().pathname.split('/').filter(Boolean)[1] ?? ''
  useEffect(() => { if (label && isId(id)) set(id, label) }, [label, id, set])
}
