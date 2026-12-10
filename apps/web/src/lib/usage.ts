/** Which menu section the user opens most, counted in this browser only. It decides which section the sidebar opens by default. */
const KEY = 'atlas.nav.usage'

const read = (): Record<string, number> => { try { return JSON.parse(localStorage.getItem(KEY) ?? '{}') } catch { return {} } }

/** One more visit to a section. */
export function bumpUsage(section: string) {
  const u = read()
  u[section] = (u[section] ?? 0) + 1
  try { localStorage.setItem(KEY, JSON.stringify(u)) } catch { /* storage blocked: the default stays the first section */ }
}

/** The most visited of `sections`, or undefined before any visit. Ties go to the earlier section. */
export function mostUsed(sections: string[]): string | undefined {
  const u = read()
  return sections.reduce<string | undefined>((best, s) => ((u[s] ?? 0) > (u[best ?? ''] ?? 0) ? s : best), undefined)
}
