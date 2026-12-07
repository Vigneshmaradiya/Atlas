/**
 * Every row of a paged list, for dropdowns that need the whole set: 200 a page (the server's maximum), up to `max`.
 * shortcut: a plain dropdown; switch to a type-ahead search when a tenant has more rows than `max`.
 */
export async function allPages<T>(get: (offset: number) => Promise<{ items: T[]; total: number }>, max = 1000): Promise<T[]> {
  const items: T[] = []
  for (let offset = 0; offset < max; offset += 200) {
    const page = await get(offset)
    items.push(...page.items)
    if (items.length >= page.total) break
  }
  return items
}
