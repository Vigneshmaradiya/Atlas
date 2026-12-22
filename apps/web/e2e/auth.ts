import { expect, type Browser, type Page } from '@playwright/test'

/** `scripts/e2e-isolated.sh` runs the API with Atlas's own sign-in (ADR 0021), the only identity mode. */

const EMAILS: Record<string, string> = { alice: 'alice@acme.test', bob: 'bob@globex.test', carol: 'carol@acme.test' }

/** Fills and submits the sign-in form that "Sign in" on the front page opens. `username` may be a dev short name (alice) or an email.
 * Does not wait for the result. */
export async function submitSignIn(page: Page, username: string, password: string) {
  await page.getByLabel('Email').fill(EMAILS[username] ?? username)
  await page.getByLabel('Password', { exact: true }).fill(password)
  await page.getByRole('button', { name: 'Sign in', exact: true }).click()
}

/** The step after signing in with a temporary password: choose your own. */
export async function chooseOwnPassword(page: Page, password: string) {
  await page.getByLabel('New password', { exact: true }).fill(password)
  await page.getByLabel('Confirm new password', { exact: true }).fill(password)
  await page.getByRole('button', { name: 'Set password and sign in' }).click()
}

/** Signs in through the real login page (Atlas's own) in a fresh context. */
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

/** As an administrator: adds a viewer and returns the temporary password (shown once). */
export async function addUser(admin: Page, name: string, email: string): Promise<string> {
  await admin.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Users' }).click()
  await admin.getByRole('button', { name: 'Add user' }).click()
  await admin.getByLabel('Full name').fill(name)
  await admin.getByLabel('Email').fill(email)
  await admin.getByRole('checkbox', { name: 'viewer' }).check()
  await admin.getByRole('button', { name: 'Create user' }).click()
  const temporary = await admin.getByLabel('Temporary password', { exact: true }).innerText()
  await admin.getByRole('button', { name: 'Done' }).click()
  return temporary
}

/** Chooses a currency in a CurrencySelect: types the code to filter, then clicks the option ("GBP - Pound Sterling (£)"). */
export async function pickCurrency(page: Page, label: string, code: string, scope: Pick<Page, 'getByRole'> = page) {
  const box = scope.getByRole('combobox', { name: label, exact: true })
  await box.click()
  await box.fill(code)
  await page.getByRole('option', { name: new RegExp(`^${code} - `) }).first().click()
  await expect(box).toHaveValue(new RegExp(`^${code} - `))
}

/** Chooses an option in one of Atlas's own selects (a combobox with a popup list); the native selectOption does not apply to them. */
export async function pick(page: Page, label: string, option: string | RegExp, scope: Pick<Page, 'getByRole'> = page) {
  await scope.getByRole('combobox', { name: label, exact: true }).click()
  await page.getByRole('option', { name: option, exact: typeof option === 'string' }).click()
}
