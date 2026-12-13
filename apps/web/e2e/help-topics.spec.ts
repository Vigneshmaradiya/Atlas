import { expect, test } from '@playwright/test'
import { HELP_TOPICS } from '../src/help/index'

const words = (s: string) => s.split(/\s+/).filter(Boolean).length
const sum = (l: string[]) => l.reduce((n, s) => n + words(s), 0)

// The guide panel shows the purpose and one tab at a time; keep each view short enough to read at a glance.
test('every help topic has 3 to 5 points and no view of the guide panel is longer than about 120 words', () => {
  const ids = new Set<string>()
  for (const t of HELP_TOPICS) {
    expect(ids.has(t.id), `${t.id} is listed twice`).toBe(false)
    ids.add(t.id)
    expect(t.how.length, `${t.id} how`).toBeGreaterThanOrEqual(3)
    expect(t.how.length, `${t.id} how`).toBeLessThanOrEqual(5)
    expect(t.steps.length, `${t.id} steps`).toBeGreaterThanOrEqual(3)
    const lead = words(t.purpose) + (t.notBuilt ? words(t.notBuilt) + 3 : 0)
    const longest = Math.max(sum(t.how), sum(t.steps), words(t.example.title) + words(t.example.text))
    expect(lead + longest, `${t.id} shows ${lead + longest} words`).toBeLessThanOrEqual(120)
  }
})
