import { expect, type Browser, type Page } from '@playwright/test'

/** Signs in through the real Keycloak login page (OIDC code flow with PKCE) in a fresh context. */
export async function loginAs(browser: Browser, username: string, password: string): Promise<Page> {
  const context = await browser.newContext()
  // Specs click links in every menu section; the sidebar folds sections by default.
  await context.addInitScript(() => localStorage.setItem('atlas.nav', JSON.stringify({ '*': true })))
  const page = await context.newPage()
  await page.goto('/')
  await page.getByRole('button', { name: 'Sign in' }).click()
  await page.getByLabel('Username or email').fill(username)
  await page.getByLabel('Password', { exact: true }).fill(password)
  await page.getByRole('button', { name: 'Sign In' }).click()
  await expect(page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Purchase orders' })).toBeVisible()
  return page
}
