/// <reference lib="dom" />
import AxeBuilder from '@axe-core/playwright'
import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

// Automated WCAG 2.2 AA checks on every main screen, in both themes. Catches contrast, missing names, bad landmarks.
// Not a substitute for keyboard and screen-reader testing, but it stops regressions.
const PAGES = ['/', '/purchase-orders', '/purchase-orders/new', '/approvals', '/approval-policy', '/stock', '/products', '/suppliers', '/warehouses', '/companies', '/users', '/roles', '/custom-fields', '/modules', '/unit-conversions', '/ask', '/dashboards', '/glossary']

test('main screens have no serious accessibility violations in light and dark', async ({ browser }) => {
  test.setTimeout(240_000) // every screen twice, one after another; CI is slower than a laptop
  const page = await loginAs(browser, 'carol', 'carol-dev')
  const failures: string[] = []
  for (const theme of ['light', 'dark']) {
    await page.evaluate((t) => { localStorage.setItem('atlas-theme', t); document.documentElement.dataset.theme = t }, theme)
    const check = async (name: string) => {
      await page.waitForLoadState('networkidle')
      const { violations } = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa']).analyze()
      for (const v of violations.filter((v) => v.impact === 'serious' || v.impact === 'critical')) {
        failures.push(`${theme} ${name}: ${v.id} (${v.impact}) x${v.nodes.length} ${v.nodes[0]?.target.join(' ')} ${v.nodes[0]?.html.slice(0, 160)} ${v.nodes[0]?.any[0]?.message ?? ''}`)
      }
    }
    for (const path of PAGES) {
      await page.goto(path)
      await page.getByRole('navigation', { name: 'Main' }).waitFor()
      await check(path)
    }
    // Record pages have an id in the address, so open the first row of their list.
    for (const list of ['/suppliers', '/products']) {
      await page.goto(list)
      await page.locator('main table a').first().click()
      await page.getByRole('heading', { level: 1 }).waitFor()
      await check(`${list}/:id`)
    }
  }
  expect(failures, failures.join('\n')).toEqual([])
  await page.context().close()
})

test('the public front page has no serious accessibility violations', async ({ page }) => {
  await page.goto('/')
  await page.getByRole('button', { name: 'Sign in' }).waitFor()
  const { violations } = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa']).analyze()
  const bad = violations.filter((v) => v.impact === 'serious' || v.impact === 'critical').map((v) => `${v.id} ${v.nodes[0]?.target.join(' ')} ${v.nodes[0]?.html.slice(0, 160)} ${v.nodes[0]?.any[0]?.message ?? ''}`)
  expect(bad, bad.join('\n')).toEqual([])
})
