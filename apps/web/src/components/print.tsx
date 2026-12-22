import { Printer } from 'lucide-react'
import { useEffect, useState, type CSSProperties, type ReactNode } from 'react'
import { createPortal, flushSync } from 'react-dom'
import { Button } from '@/components/ui/button'
import { useBranding, useLogoUrl } from '@/lib/branding'
import { useMe } from '@/shell/me'

type Cell = string | number | null | undefined

export type Signature = string | { label: string; people: SignPerson[] }
export type SignPerson = { name: string; role?: string; date: string; image?: string }

export type PrintSheetProps = {
  /** Picks the legal text set in Administration > Branding (terms, payment details). */
  docType: string
  title: string
  number?: string
  date?: string
  /** Who the document is between: supplier, customer, ship-to. One block each. */
  parties?: { label: string; lines: Cell[] }[]
  /** Small label and value pairs under the header (currency, warehouse, due date). */
  facts?: [string, Cell][]
  columns?: { header: string; align?: 'right' }[]
  rows?: Cell[][]
  /** Label and amount pairs; the last is drawn as the grand total. */
  totals?: [string, string][]
  notes?: string | null
  /** Signature lines, for example `['Prepared by', 'Authorised by']`. An entry with people prints their signature image (when
   * they have one), name and date above the line; only pass people who really prepared or approved this document. */
  signatures?: Signature[]
  /** Set on a sheet that is printed on request next to the page's own sheet: while it exists, only it prints. */
  exclusive?: boolean
  children?: ReactNode
}

/** True while the browser is printing: the print media query matches, or print has just been asked for. */
function usePrinting() {
  const [printing, setPrinting] = useState(() => typeof window !== 'undefined' && window.matchMedia('print').matches)
  useEffect(() => {
    const mq = window.matchMedia('print')
    // flushSync: the sheet must be in the DOM before the browser lays out the pages.
    const on = () => flushSync(() => setPrinting(true))
    const off = () => setPrinting(false)
    const change = () => setPrinting(mq.matches)
    window.addEventListener('beforeprint', on)
    window.addEventListener('afterprint', off)
    mq.addEventListener('change', change)
    return () => { window.removeEventListener('beforeprint', on); window.removeEventListener('afterprint', off); mq.removeEventListener('change', change) }
  }, [])
  return printing
}

/**
 * The printed form of a document: a clean A4 page with the organisation's letterhead, parties, lines, totals, notes, legal
 * text and signature lines. It exists only while printing (so it never doubles the text on the screen) and is placed beside
 * the app, where the print stylesheet in index.css hides everything else. "Save as PDF" is the browser's print dialog.
 */
export function PrintSheet({ docType, title, number, date, parties = [], facts = [], columns = [], rows = [], totals = [], notes, signatures = [], exclusive, children }: PrintSheetProps) {
  const printing = usePrinting()
  const { me } = useMe()
  const branding = useBranding().data
  const logo = useLogoUrl()
  if (!printing) return null
  const legal = branding?.doc_texts[docType]
  const style = { '--print-accent': branding?.accent_colour ?? '#1f4e79' } as CSSProperties
  return createPortal(
    <div id="print-root" style={style} data-testid="print-sheet" data-exclusive={exclusive ? '' : undefined}>
      <header className="ps-head">
        <div className="ps-org">
          {logo && <img src={logo} alt="" className="ps-logo" />}
          <div>
            <div className="ps-org-name">{branding?.legal_name || me?.tenant_name}</div>
            {branding?.address_lines.map((l) => <div key={l}>{l}</div>)}
            {branding?.tax_number && <div>{branding.tax_number}</div>}
          </div>
        </div>
        <div className="ps-doc">
          <h1>{title}</h1>
          {number && <div className="ps-number">{number}</div>}
          {date && <div>{date}</div>}
        </div>
      </header>
      {parties.length > 0 && (
        <section className="ps-parties">
          {parties.map((p) => (
            <div key={p.label}>
              <h2>{p.label}</h2>
              {p.lines.filter(Boolean).map((l, i) => <div key={i}>{l}</div>)}
            </div>
          ))}
        </section>
      )}
      {facts.some(([, v]) => v) && (
        <dl className="ps-facts">
          {facts.filter(([, v]) => v).map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}
        </dl>
      )}
      {columns.length > 0 && (
        <table className="ps-table">
          <thead><tr>{columns.map((c) => <th key={c.header} className={c.align === 'right' ? 'r' : undefined}>{c.header}</th>)}</tr></thead>
          <tbody>
            {rows.map((r, i) => <tr key={i}>{r.map((v, j) => <td key={j} className={columns[j]?.align === 'right' ? 'r' : undefined}>{v}</td>)}</tr>)}
          </tbody>
        </table>
      )}
      {totals.length > 0 && (
        <dl className="ps-totals">
          {totals.map(([k, v], i) => <div key={k} className={i === totals.length - 1 ? 'grand' : undefined}><dt>{k}</dt><dd>{v}</dd></div>)}
        </dl>
      )}
      {children}
      {notes && <section className="ps-block"><h2>Notes</h2><p>{notes}</p></section>}
      {legal && <section className="ps-block"><h2>Terms</h2><p>{legal}</p></section>}
      {signatures.length > 0 && (
        <div className="ps-signs">
          {signatures.map((s) => {
            const { label, people } = typeof s === 'string' ? { label: s, people: [] } : s
            return (
              <div key={label}>
                {people.map((p) => (
                  <div key={p.name} className="ps-sign-person">
                    {p.image && <img src={p.image} alt={`Signature of ${p.name}`} />}
                    {p.name}{p.role ? ` (${p.role})` : ''}, {p.date}
                  </div>
                ))}
                <span>{label}</span>
              </div>
            )
          })}
        </div>
      )}
      {branding?.footer_text && <footer className="ps-foot">{branding.footer_text}</footer>}
    </div>,
    document.body,
  )
}

/** Opens the browser's print dialog. The window title becomes the suggested file name for "Save as PDF". */
export function PrintButton({ label }: { label: string }) {
  return (
    <Button variant="outline" onClick={() => {
      const before = document.title
      document.title = label
      window.print()
      document.title = before
    }}>
      <Printer className="size-4" aria-hidden /> Print
    </Button>
  )
}
