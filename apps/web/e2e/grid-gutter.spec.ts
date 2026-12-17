/// <reference lib="dom" />
import { expect, test, type Page } from '@playwright/test'
import { loginAs } from './auth.js'

// One inner gutter per card (--panel-pad): the toolbar title, the header's first cell, the first row's first cell and the empty or loading
// content share one left edge, and the right edges (actions, header, rows) line up too. Every measure is in pixels, within 1px.
type Edges = { fits: boolean; title: number; actionsRight: number; head?: [number, number]; row?: [number, number]; box?: [number, number] }

async function edges(page: Page): Promise<Edges> {
  return page.locator('[data-grid]').first().evaluate((g) => {
    const inner = (el: Element): [number, number] => {
      const r = el.getBoundingClientRect(), cs = getComputedStyle(el)
      return [r.left + parseFloat(cs.paddingLeft), r.right - parseFloat(cs.paddingRight)]
    }
    const title = g.querySelector('[data-grid-title]')!.getBoundingClientRect().left
    const actionsRight = g.querySelector('[data-grid-actions]')!.getBoundingClientRect().right
    const th = g.querySelector('thead th'), ths = g.querySelectorAll('thead th'), td = g.querySelector('tbody td')
    const lastTh = ths[ths.length - 1], tds = g.querySelectorAll('tbody tr:first-child td'), lastTd = tds[tds.length - 1]
    const loading = g.querySelector('[aria-label="Loading"]'), dashed = g.querySelector('[class*="border-dashed"]')
    const scroller = g.querySelector('thead')?.closest('div')
    const out: Edges = { title, actionsRight, fits: !scroller || scroller.scrollWidth <= scroller.clientWidth + 1 }
    if (th && td) { out.head = [inner(th)[0], inner(lastTh)[1]]; out.row = [inner(td)[0], inner(lastTd)[1]] }
    if (loading) { const row = loading.children[1]; out.row = [inner(row)[0], inner(row)[1]]; out.head = [inner(loading.children[0])[0], inner(loading.children[0])[1]] }
    if (dashed) { const r = dashed.getBoundingClientRect(); out.box = [r.left, r.right] }
    return out
  })
}

function check(label: string, e: Edges) {
  const near = (a: number, b: number, what: string) => expect(Math.abs(a - b), `${label}: ${what} (${a} vs ${b})`).toBeLessThanOrEqual(1)
  if (e.head) { near(e.head[0], e.title, 'header first cell vs title'); if (e.fits) near(e.head[1], e.actionsRight, 'header last cell vs actions') }
  if (e.row) { near(e.row[0], e.title, 'first row first cell vs title'); if (e.fits) near(e.row[1], e.actionsRight, 'first row last cell vs actions') }
  if (e.box) { near(e.box[0], e.title, 'empty box vs title'); near(e.box[1], e.actionsRight, 'empty box right vs actions') }
  expect(e.head || e.row || e.box, `${label}: nothing to compare`).toBeTruthy()
}

for (const [name, path] of [['inbox', '/approvals'], ['requisitions', '/requisitions'], ['purchase orders', '/purchase-orders'], ['stock ledger', '/stock-ledger']] as const) {
  test(`grid gutter: ${name}`, async ({ browser }) => {
    const page = await loginAs(browser, 'alice', 'alice-dev')
    await page.goto(path)
    await page.locator('[data-grid] [data-grid-title]').first().waitFor()
    await page.waitForLoadState('networkidle')
    check(name, await edges(page))
    await page.context().close()
  })
}

test('grid gutter: a record page items grid', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  await page.goto('/purchase-orders')
  await page.locator('[data-grid]').first().waitFor()
  const link = page.locator('main table a').first()
  // shortcut: needs one purchase order in the database; an empty database skips this page (the other five pages still run).
  test.skip(!(await link.waitFor({ timeout: 5000 }).then(() => true, () => false)), 'no purchase order to open') // isVisible() ignores its timeout, so it raced the rows loading
  await link.click()
  await page.getByRole('heading', { level: 1 }).waitFor()
  await page.locator('[data-grid] [data-grid-title]').first().waitFor()
  await page.waitForLoadState('networkidle')
  check('record items', await edges(page))
  await page.context().close()
})

test('grid gutter: the loading state uses the same edges', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  await page.route('**/*', async (route) => {
    const r = route.request()
    if (['fetch', 'xhr'].includes(r.resourceType()) && /purchase-orders/.test(r.url())) await new Promise((res) => setTimeout(res, 2500))
    await route.continue()
  })
  await page.goto('/purchase-orders')
  await page.locator('[data-grid] [aria-label="Loading"]').first().waitFor()
  const e = await edges(page)
  expect(e.row, 'skeleton row present').toBeTruthy()
  check('loading', e)
  await page.context().close()
})
