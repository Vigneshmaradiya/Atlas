import type { ReactNode } from 'react'

// shortcut: headings, bullet and numbered lists, pipe tables, rules, **bold**, *italic* and `code` only; no links, images or HTML
// (the text is data, never markup: everything is React text). Upgrade to a full parser if more is ever needed.
function inline(s: string): ReactNode[] {
  return s.split(/(\*\*[^*]+\*\*|`[^`]+`|(?<![*\w])\*[^*\s][^*]*\*(?![*\w]))/).map((p, i) =>
    p.startsWith('**') && p.endsWith('**') && p.length > 4 ? <strong key={i}>{p.slice(2, -2)}</strong>
      : p.startsWith('`') && p.endsWith('`') && p.length > 2 ? <code key={i} className="rounded bg-muted px-1 py-0.5 text-[0.9em]">{p.slice(1, -1)}</code>
        : p.length > 2 && p.startsWith('*') && p.endsWith('*') && !p.startsWith('**') ? <em key={i}>{p.slice(1, -1)}</em>
          : p)
}

const cells = (line: string) => line.trim().replace(/^\|/, '').replace(/\|$/, '').split('|').map((c) => c.trim())
const isRow = (line: string) => /^\s*\|.*\|\s*$/.test(line)
const isRule = (line: string) => isRow(line) && cells(line).every((c) => /^:?-{2,}:?$/.test(c))
const numeric = (c: string) => /^[-+(]?[^\d\s]{0,3}\s?[\d,]+(\.\d+)?\s?(%|[A-Za-z]{0,3})?\)?$/.test(c)

/** Renders the small markdown subset used by the glossary and by Ask Atlas answers as React elements. */
export function Markdown({ text }: { text: string }) {
  const out: ReactNode[] = []
  const lines = text.split('\n')
  let list: { ordered: boolean; items: string[] } | undefined
  const flush = () => {
    if (!list) return
    const Tag = list.ordered ? 'ol' : 'ul'
    out.push(<Tag key={`l${out.length}`} className={list.ordered ? 'list-decimal space-y-1 pl-6' : 'list-disc space-y-1 pl-6'}>{list.items.map((l, i) => <li key={i}>{inline(l)}</li>)}</Tag>)
    list = undefined
  }
  for (let n = 0; n < lines.length; n++) {
    const line = lines[n].trimEnd()
    if (isRow(line) && n + 1 < lines.length && isRule(lines[n + 1])) {
      flush()
      const head = cells(line)
      const body: string[][] = []
      n += 2
      while (n < lines.length && isRow(lines[n])) body.push(cells(lines[n++]))
      n--
      out.push(
        <div key={`t${n}`} className="overflow-x-auto rounded-card ring-1 ring-border/70">
          <table className="w-full text-left text-sm">
            <thead className="bg-muted/60"><tr>{head.map((h, i) => <th key={i} scope="col" className={`px-3 py-2 font-medium ${body.length && body.every((r) => numeric(r[i] ?? '')) ? 'text-right' : ''}`}>{inline(h)}</th>)}</tr></thead>
            <tbody>{body.map((r, ri) => <tr key={ri} className="border-t border-border/60">{head.map((_, i) => <td key={i} className={`px-3 py-2 ${numeric(r[i] ?? '') ? 'text-right tabular-nums' : ''}`}>{inline(r[i] ?? '')}</td>)}</tr>)}</tbody>
          </table>
        </div>,
      )
      continue
    }
    const h = /^(#{1,4})\s+(.*)$/.exec(line)
    const ul = /^\s*[-*•]\s+(.*)$/.exec(line)
    const ol = /^\s*\d+[.)]\s+(.*)$/.exec(line)
    if (ul || ol) {
      const ordered = !!ol
      if (list && list.ordered !== ordered) flush()
      list = list ?? { ordered, items: [] }
      list.items.push((ul ?? ol)![1])
      continue
    }
    flush()
    if (h) out.push(h[1].length === 1 ? <h2 key={n} className="pt-2 text-xl font-medium tracking-[-0.01em]">{inline(h[2])}</h2> : <h3 key={n} className="pt-1 text-base font-medium">{inline(h[2])}</h3>)
    else if (/^\s*([-*_])\1{2,}\s*$/.test(line)) out.push(<hr key={n} className="border-border/70" />)
    else if (line.trim()) out.push(<p key={n}>{inline(line)}</p>)
  }
  flush()
  return <div className="space-y-3 text-sm leading-relaxed">{out}</div>
}
