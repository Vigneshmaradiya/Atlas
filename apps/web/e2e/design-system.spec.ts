import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'
import { crumbsFor } from '../src/shell/crumbs'

// ADR 0058: one design system. These guard the owner's alignment complaints (unlabelled selects, mixed heights, raw slugs).

test('breadcrumbs never show a raw address segment', () => {
  const routes = ['/stock-ledger', '/customer-statement', '/approval-policy', '/currencies', '/purchase-orders/new', '/trial-balance', '/payables-aging', '/account']
  for (const r of routes) {
    for (const c of crumbsFor(r)) {
      expect(c.label, `${r}: ${c.label}`).not.toMatch(/^[a-z0-9]+(-[a-z0-9]+)+$/)
    }
  }
  expect(crumbsFor('/stock-ledger').map((c) => c.label)).toContain('Movement ledger')
  expect(crumbsFor('/purchase-orders/0b1c2d3e-aaaa-bbbb-cccc-000000000000', 'PO-000104').at(-1)?.label).toBe('PO-000104')
})

const PROOF = ['/customer-statement', '/stock-ledger', '/approval-policy', '/currencies']

test('every filter-bar control is named and the controls share one height', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  for (const path of PROOF) {
    await page.goto(path)
    const bar = page.locator('[data-filter-bar]').first()
    await expect(bar).toBeVisible()
    const controls = bar.locator('input:not([type=hidden]):not([aria-hidden]), [role=combobox], select, textarea')
    const n = await controls.count()
    expect(n, path).toBeGreaterThan(0)
    const heights: number[] = []
    for (let i = 0; i < n; i++) {
      const c = controls.nth(i)
      if (!(await c.isVisible())) continue
      const name = await c.evaluate((el) => {
        const e = el as HTMLInputElement
        return e.getAttribute('aria-label') || (e.labels && e.labels[0]?.textContent) || e.getAttribute('aria-labelledby') || ''
      })
      expect(name, `${path} control ${i} has an accessible name`).not.toBe('')
      const box = await c.boundingBox()
      if (box) heights.push(Math.round(box.height))
    }
    expect(new Set(heights).size, `${path} heights ${heights}`).toBe(1)
  }
})

for (const [w, h] of [[1440, 900], [1920, 1080]]) {
  test(`shell fits ${w}x${h}`, async ({ browser }) => {
    const page = await loginAs(browser, 'alice', 'alice-dev')
    await page.setViewportSize({ width: w, height: h })
    await page.goto('/stock-ledger')
    const main = page.locator('main#main')
    expect((await main.boundingBox())!.y + (await main.boundingBox())!.height).toBeCloseTo(h, 0)
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true)
  })
}

test('theme choice persists across a reload', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  const theme = () => page.evaluate(() => document.documentElement.dataset.theme)
  await page.getByRole('button', { name: 'Change theme' }).click()
  await page.getByRole('menuitemradio', { name: 'Dark' }).click()
  await expect.poll(theme).toBe('dark')
  await page.reload()
  await expect.poll(theme).toBe('dark')
})
