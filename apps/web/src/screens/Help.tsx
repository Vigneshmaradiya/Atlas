import { useState } from 'react'
import { Link } from 'react-router'
import { EmptyState, PageHeader, Section } from '@/components/page'
import { Input } from '@/components/ui/input'
import { gettingStarted, HELP_GROUPS, type HelpTopic } from '@/help'
import { PageScrollProgress } from '@/components/page-scroll-progress'
import { USER_GUIDE } from '@/screens/auth/install'

const text = (t: HelpTopic) => [t.title, t.purpose, t.keywords ?? '', ...t.how, ...t.steps, t.example.text].join(' ').toLowerCase()

/** The help index: a first-day path and every page's guide, searchable. The words come from src/help, the same data the guide panels show. */
export default function Help() {
  const [q, setQ] = useState('')
  const words = q.toLowerCase().split(/\s+/).filter(Boolean)
  const groups = HELP_GROUPS
    .map((g) => ({ ...g, topics: g.topics.filter((t) => { const hay = text(t); return words.every((w) => hay.includes(w)) }) }))
    .filter((g) => g.topics.length > 0)
  return (
    <div className="space-y-8">
      <PageScrollProgress />
      <PageHeader title="Help" description="What each page is for and how to set it up. Every page also has a guide at its top that you can close." />
      <p className="text-sm text-muted-foreground">Looking for more? The <a href={USER_GUIDE} target="_blank" rel="noreferrer" className="font-medium text-foreground underline underline-offset-4">user guide</a> has a page for each task, a glossary and troubleshooting.</p>
      <Section title={gettingStarted.title} description={gettingStarted.intro}>
        <ol aria-label={gettingStarted.title} className="divide-y rounded-card bg-card shadow-soft ring-1 ring-border/70">
          {gettingStarted.steps.map((s, i) => (
            <li key={s.title} className="flex gap-3 px-4 py-3">
              <span className="w-6 shrink-0 text-sm font-semibold tabular-nums text-muted-foreground">{i + 1}</span>
              <div className="min-w-0 flex-1 text-sm">
                <Link to={s.path} className="font-medium underline-offset-4 hover:underline">{s.title}</Link>
                <p className="text-muted-foreground">{s.text}</p>
              </div>
            </li>
          ))}
        </ol>
      </Section>
      <Section title="Every page, explained">
        <div className="max-w-md space-y-1.5">
          <label htmlFor="help-search" className="text-sm font-medium">Search help</label>
          <Input id="help-search" type="search" placeholder="For example approval, supplier, currency" value={q} onChange={(e) => setQ(e.target.value)} />
        </div>
        {groups.length === 0 && <EmptyState title="Nothing matches" hint="Try one word, such as invoice or role." />}
        {groups.map((g) => (
          <section key={g.label} aria-label={g.label} className="space-y-2">
            <h3 className="text-sm font-semibold text-muted-foreground">{g.label}</h3>
            <ul className="divide-y rounded-card bg-card shadow-soft ring-1 ring-border/70">
              {g.topics.map((t) => (
                <li key={t.id} id={`help-${t.id}`} className="px-4 py-3 text-sm">
                  <Link to={t.path} className="font-medium underline-offset-4 hover:underline">{t.title}</Link>
                  <p className="text-muted-foreground">{t.purpose}</p>
                </li>
              ))}
            </ul>
          </section>
        ))}
      </Section>
    </div>
  )
}
