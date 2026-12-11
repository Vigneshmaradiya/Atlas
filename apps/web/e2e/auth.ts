import { expect, type Browser, type Page } from '@playwright/test'

/** `scripts/e2e-isolated.sh` runs the API with Atlas's own sign-in (native, the default there) and exports E2E_IDENTITY.
 * Against a dev stack still on Keycloak, leave it unset or set `keycloak`: the specs then use Keycloak's login page. */
export const native = (process.env.E2E_IDENTITY ?? 'keycloak') === 'native'

const EMAILS: Record<string, string> = { alice: 'alice@acme.test', bob: 'bob@globex.test', carol: 'carol@acme.test' }

/** Fills and submits the sign-in form that "Sign in" on the front page opens. `username` may be a dev short name (alice) or an email.
 * Does not wait for the result. */
export async function submitSignIn(page: Page, username: string, password: string) {
  if (native) {
    await page.getByLabel('Email').fill(EMAILS[username] ?? username)
    await page.getByLabel('Password', { exact: true }).fill(password)
    await page.getByRole('button', { name: 'Sign in', exact: true }).click()
  } else {
    await page.getByLabel('Username or email').fill(username)
    await page.getByLabel('Password', { exact: true }).fill(password)
    await page.getByRole('button', { name: 'Sign In' }).click()
  }
}

/** The step after signing in with a temporary password: choose your own. */
export async function chooseOwnPassword(page: Page, password: string) {
  if (native) {
    await page.getByLabel('New password', { exact: true }).fill(password)
    await page.getByLabel('Confirm new password', { exact: true }).fill(password)
    await page.getByRole('button', { name: 'Set password and sign in' }).click()
  } else {
    await page.getByLabel('New Password', { exact: true }).fill(password)
    await page.getByLabel('Confirm password').fill(password)
    await page.getByRole('button', { name: 'Submit' }).click()
  }
}

/** Signs in through the real login page (Atlas's own, or Keycloak's) in a fresh context. */
export async function loginAs(browser: Browser, username: string, password: string, opts: { spaces?: boolean } = {}): Promise<Page> {
  const context = await browser.newContext()
  // Specs click links in every menu section; the sidebar folds sections by default.
  await context.addInitScript(() => localStorage.setItem('atlas.nav', JSON.stringify({ '*': true })))
  // Likewise the shell opens in the Overview ('all'), where every link is present; the spaces spec opts out with { spaces: true }.
  if (!opts.spaces) await context.addInitScript(() => localStorage.setItem('atlas.space', 'all'))
  const page = await context.newPage()
  await page.goto('/')
  await page.getByRole('button', { name: 'Sign in' }).click()
  await submitSignIn(page, username, password)
  await expect(page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Purchase orders' })).toBeVisible()
  return page
}
