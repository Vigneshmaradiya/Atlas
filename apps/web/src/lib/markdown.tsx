import type { ReactNode } from 'react'

// shortcut: headings, bullet lists, paragraphs, **bold** and `code` only; no links, images or HTML (the text is data, never markup).
// Upgrade to a full parser if the glossary needs tables or links.
function inline(s: string): ReactNode[] {
  return s.split(/(\*\*[^*]+\*\*|`[^`]+`)/).map((p, i) =>
    p.startsWith('**') && p.endsWith('**') && p.length > 4 ? <strong key={i}>{p.slice(2, -2)}</strong>
      : p.startsWith('`') && p.endsWith('`') && p.length > 2 ? <code key={i} className="rounded bg-muted px-1 py-0.5 text-[0.9em]">{p.slice(1, -1)}</code> : p)
}

/** Renders the small markdown subset used by the glossary as React elements. */
export function Markdown({ text }: { text: string }) {
  const out: ReactNode[] = []
  let list: string[] = []
  const flush = () => { if (list.length) { out.push(<ul key={`u${out.length}`} className="list-disc space-y-1 pl-6">{list.map((l, i) => <li key={i}>{inline(l)}</li>)}</ul>); list = [] } }
  text.split('\n').forEach((raw, n) => {
    const line = raw.trimEnd()
    const h = /^(#{1,3})\s+(.*)$/.exec(line)
    const li = /^\s*[-*]\s+(.*)$/.exec(line)
    if (li) { list.push(li[1]); return }
    flush()
    if (h) out.push(h[1].length === 1 ? <h2 key={n} className="pt-2 text-xl font-medium tracking-[-0.01em]">{inline(h[2])}</h2> : <h3 key={n} className="pt-2 text-base font-semibold">{inline(h[2])}</h3>)
    else if (line.trim()) out.push(<p key={n}>{inline(line)}</p>)
  })
  flush()
  return <div className="space-y-3 text-sm leading-relaxed">{out}</div>
}
