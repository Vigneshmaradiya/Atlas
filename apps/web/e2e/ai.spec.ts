import { expect, test, type Page } from '@playwright/test'
import { loginAs } from './auth.js'

// Written for the admin (carol) and a plain user (bob) of the dev organisation.
test('AI is off by default, and the settings page explains what leaves the system', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  await page.goto('/ai')
  await expect(page.getByRole('heading', { name: 'AI assistant' })).toBeVisible()
  await expect(page.getByRole('switch', { name: /Turn on AI/ })).not.toBeChecked()
  await expect(page.getByText(/sent to the provider you choose/)).toBeVisible()
  // The server refuses to switch AI on without an endpoint and model.
  await page.getByRole('switch', { name: /Turn on AI/ }).check()
  await page.getByRole('button', { name: 'Save' }).click()
  await expect(page.getByText(/endpoint and model are required/i)).toBeVisible()
  await page.context().close()
})

test('someone without ai.settings has no AI settings page', async ({ browser }) => {
  const page = await loginAs(browser, 'bob', 'bob-dev')
  await expect(page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'AI assistant' })).toHaveCount(0)
  await page.context().close()
})

// One file on purpose: these tests switch AI on and off for the whole organisation, so they must not run in parallel with each other.
// Needs the API started with ATLAS_AI_FAKE=1 (scripts/e2e-isolated.sh does): a deterministic stand-in for a model, so no real provider is called.

async function setAi(page: Page, on: boolean) {
  await page.goto('/ai')
  const sw = page.getByRole('switch', { name: /Turn on AI/ })
  await expect(sw).toBeVisible()
  if (on) {
    await page.getByLabel('Endpoint').fill('https://example.test/v1')
    await page.getByLabel('Model', { exact: true }).fill('fake')
    await sw.check()
  } else await sw.uncheck()
  await page.getByRole('button', { name: 'Save' }).click()
  await expect(page.getByText(on ? 'AI is on for your organisation' : 'AI is off')).toBeVisible()
}

test('without a model, the drawer offers rule-based examples that run reports and can be pinned to Home', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  await page.getByRole('button', { name: 'Ask Atlas' }).click()
  const drawer = page.getByRole('dialog', { name: 'Ask Atlas' })
  await expect(drawer.getByText('Free-form questions need an AI model')).toBeVisible()
  await expect(drawer.getByRole('textbox', { name: 'Your question' })).toBeDisabled()
  await drawer.getByRole('button', { name: 'Which suppliers do we spend the most with?' }).click()
  const answer = drawer.getByRole('article', { name: /Which suppliers do we spend the most with/ })
  await expect(answer.getByText(/rule-based example/)).toBeVisible()
  const steps = answer.getByRole('button', { name: 'Reasoning, 1 step' })
  await expect(steps).toHaveAttribute('aria-expanded', 'false')
  await steps.click()
  await expect(answer.getByText(/Ran a report on Purchase orders/)).toBeVisible()
  await answer.getByRole('button', { name: 'Pin to Home' }).click()
  await page.getByLabel('Name').fill('Ask e2e: spend by supplier')
  await page.getByRole('button', { name: 'Pin to Home' }).last().click()
  await expect(answer.getByText('Pinned to Home')).toBeVisible()
  await page.keyboard.press('Escape')
  await page.goto('/')
  await expect(page.getByRole('region', { name: 'Ask e2e: spend by supplier' })).toBeVisible()
  await page.context().close()
})

test('with the test provider, a question runs a read-only report, shows its steps and respects data sources', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  await setAi(page, true)
  try {
    await page.goto('/ask')
    await expect(page.getByRole('heading', { name: 'Ask Atlas', level: 1 })).toBeVisible()
    const box = page.getByRole('textbox', { name: 'Your question' })
    await box.fill('Which suppliers get most of our spend?')
    await box.press('Enter')
    const answer = page.getByRole('article', { name: /Which suppliers get most/ })
    await expect(answer.getByText(/Test provider: here is the report I ran/)).toBeVisible()
    await answer.getByRole('button', { name: 'Reasoning, 1 step' }).click()
    await expect(answer.getByText(/Ran a report on Purchase orders: .*grouped by Supplier/)).toBeVisible()
    await expect(answer.getByRole('button', { name: 'Pin to Home' })).toBeVisible()
    // A data-source chip that excludes the dataset: the tool is refused and the answer says so.
    const stock = page.getByRole('button', { name: 'Stock', exact: true })
    await stock.click()
    await expect(stock).toHaveAttribute('aria-pressed', 'true')
    await box.fill('Which suppliers get most of our spend again?')
    await box.press('Enter')
    const second = page.getByRole('article', { name: /spend again/ })
    await expect(second.getByText(/could not be run for you/)).toBeVisible()
    await second.getByRole('button', { name: 'Reasoning, 1 step' }).click()
    await expect(second.getByText(/refused/)).toBeVisible()
  } finally {
    await setAi(page, false)
  }
  await page.context().close()
})
