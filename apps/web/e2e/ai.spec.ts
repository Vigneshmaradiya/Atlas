import { expect, test, type Page } from '@playwright/test'
import AxeBuilder from '@axe-core/playwright'
import http from 'node:http'
import type { AddressInfo } from 'node:net'
import { loginAs, pick } from './auth.js'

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

test('an answer becomes a dashboard that is shared with a role and set as Home', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  await page.getByRole('button', { name: 'Ask Atlas' }).click()
  const drawer = page.getByRole('dialog', { name: 'Ask Atlas' })
  await drawer.getByRole('button', { name: 'Where has stock moved the most?' }).click()
  await drawer.getByRole('button', { name: 'Add to dashboard' }).click()
  await page.getByLabel('Report name').fill('Ask e2e: stock by warehouse')
  await page.getByLabel('New dashboard name').fill('Ask e2e board')
  await page.getByRole('button', { name: 'Add to dashboard' }).last().click()
  await expect(drawer.getByText('On dashboard Ask e2e board')).toBeVisible()
  await page.keyboard.press('Escape')
  await page.goto('/dashboards')
  await expect(page.getByRole('heading', { name: 'Dashboards', level: 1 })).toBeVisible()
  await page.getByRole('button', { name: /Ask e2e board/ }).click()
  await expect(page.getByRole('region', { name: 'Ask e2e: stock by warehouse' })).toBeVisible()
  // Tile refresh button exists and is named for its tile.
  await page.getByRole('button', { name: 'Refresh Ask e2e: stock by warehouse' }).click()
  await page.getByRole('button', { name: 'Set as my Home' }).click()
  await expect(page.getByRole('button', { name: 'Remove from Home' })).toBeVisible()
  await page.goto('/')
  await expect(page.getByRole('region', { name: 'Dashboard Ask e2e board' })).toBeVisible()
  // Private: someone else of the same organisation does not see it until it is shared with a role they hold.
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  await alice.goto('/dashboards')
  await expect(alice.getByRole('heading', { name: 'Dashboards', level: 1 })).toBeVisible()
  await expect(alice.getByRole('button', { name: /Ask e2e board/ })).toHaveCount(0)
  await page.goto('/dashboards')
  await page.getByRole('button', { name: /Ask e2e board/ }).click()
  await page.getByRole('button', { name: 'Edit' }).click()
  await pick(page, 'Share with', 'admin')
  await page.getByRole('button', { name: 'Save' }).click()
  await expect(page.getByText('Shared with admin')).toBeVisible()
  await alice.reload()
  await alice.getByRole('button', { name: /Ask e2e board/ }).click()
  await expect(alice.getByText('Shared with you')).toBeVisible()
  await expect(alice.getByRole('region', { name: 'Ask e2e: stock by warehouse' })).toBeVisible()
  await expect(alice.getByRole('button', { name: 'Edit' })).toHaveCount(0)
  // Delete (owner), after which the Home dashboard is gone too.
  await page.getByRole('button', { name: 'Delete' }).click()
  await page.getByRole('button', { name: 'Delete dashboard' }).click()
  await expect(page.getByText('Dashboard deleted')).toBeVisible()
  await alice.context().close()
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
    // The enabled composer (dark card, placeholder) and an answer have no serious contrast or naming violations, in both themes.
    for (const theme of ['light', 'dark']) {
      await page.evaluate((t) => { localStorage.setItem('atlas-theme', t); document.documentElement.dataset.theme = t }, theme)
      const { violations } = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa']).analyze()
      const bad = violations.filter((v) => v.impact === 'serious' || v.impact === 'critical').map((v) => `${theme}: ${v.id} ${v.nodes[0]?.target.join(' ')} ${v.nodes[0]?.any[0]?.message ?? ''}`)
      expect(bad, bad.join('\n')).toEqual([])
    }
  } finally {
    await setAi(page, false)
  }
  await page.context().close()
})

test('an administrator edits the glossary, sees the diff between versions, and another organisation never sees it', async ({ browser }) => {
  const stamp = Date.now()
  const page = await loginAs(browser, 'carol', 'carol-dev')
  await page.goto('/glossary')
  await expect(page.getByRole('heading', { name: 'Company glossary' })).toBeVisible()
  const first = `# Terms ${stamp}\n\n- **Margin**: sales less cost`
  await page.getByRole('button', { name: /Write the glossary|Edit/ }).first().click()
  await page.getByLabel('Glossary (markdown)').fill(first)
  await page.getByLabel('What changed (optional)').fill('first')
  await page.getByRole('button', { name: 'Save new version' }).click()
  await expect(page.getByRole('heading', { name: `Terms ${stamp}` })).toBeVisible()
  await page.getByRole('button', { name: 'Edit' }).click()
  await page.getByLabel('Glossary (markdown)').fill(`${first}\n- **Lead time**: days from order to receipt`)
  await page.getByRole('button', { name: 'Save new version' }).click()
  await expect(page.getByText('Lead time', { exact: false }).first()).toBeVisible()
  const diff = page.getByRole('group', { name: /Changes from version/ })
  await expect(diff).toContainText('Added: - **Lead time**: days from order to receipt')
  expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([])
  await page.context().close()

  // Bob (Globex, viewer) has his own, empty glossary and cannot write; writing is refused by the API too (Rust test).
  const bob = await loginAs(browser, 'bob', 'bob-dev')
  await bob.goto('/glossary')
  await expect(bob.getByRole('heading', { name: 'Company glossary' })).toBeVisible()
  await expect(bob.getByText(`Terms ${stamp}`)).toHaveCount(0)
  await expect(bob.getByRole('button', { name: 'Edit' })).toHaveCount(0)
  await bob.context().close()
})

// A loopback stand-in for a model provider: lists three models for the right key, 401 for any other, answers a chat request.
// The organisation ticks "Allow a private-network ... address" (as an administrator of a local model would); no real provider is called.
const GOOD_KEY = 'e2e-provider-key-4242'
test('an administrator connects a custom provider with a key, picks a model from the list, tests it, and the key is never shown again', async ({ browser }) => {
  const seen: string[] = []
  const server = http.createServer((req, res) => {
    seen.push(`${req.method} ${req.url} ${req.headers.authorization ?? ''}`)
    res.setHeader('content-type', 'application/json')
    if (req.headers.authorization !== `Bearer ${GOOD_KEY}`) { res.statusCode = 401; res.end(JSON.stringify({ error: { message: 'bad key' } })); return }
    if (req.url === '/v1/models') res.end(JSON.stringify({ data: [{ id: 'fake-small' }, { id: 'fake-large' }, { id: 'other-model' }] }))
    else res.end(JSON.stringify({ choices: [{ message: { content: 'OK' } }] }))
  })
  await new Promise<void>((r) => server.listen(0, '127.0.0.1', r))
  const url = `http://127.0.0.1:${(server.address() as AddressInfo).port}/v1`
  const page = await loginAs(browser, 'carol', 'carol-dev')
  const bodies: string[] = []
  page.on('response', async (r) => { if (r.url().includes('/ai/')) bodies.push(await r.text().catch(() => '')) })
  try {
    await page.goto('/ai')
    await expect(page.getByRole('heading', { name: 'Provider' })).toBeVisible()
    // A preset has one fixed address (no endpoint box), and cannot be switched on without a key.
    await pick(page, 'Provider', 'OpenAI')
    await expect(page.getByText('Atlas will call https://api.openai.com/v1.')).toBeVisible()
    await expect(page.getByLabel('Endpoint')).toHaveCount(0)
    await expect(page.getByRole('button', { name: 'Connect', exact: true })).toBeDisabled()
    await page.getByLabel('Model', { exact: true }).fill('gpt-test')
    await page.getByRole('switch', { name: /Turn on AI/ }).check()
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText(/add the provider's API key before switching AI on/)).toBeVisible()
    await page.getByRole('switch', { name: /Turn on AI/ }).uncheck()

    // Custom model: wrong key first, with the provider's own reason; then the right key.
    await pick(page, 'Provider', /^Custom model/)
    await page.getByLabel('Endpoint').fill(url)
    await page.getByLabel(/Allow a private-network/).check()
    await page.getByLabel('API key (optional)').fill('wrong-key-123456')
    await page.getByRole('button', { name: 'Connect', exact: true }).click()
    await expect(page.getByText(/the provider rejected the key \(HTTP 401\): bad key/)).toBeVisible()
    await page.getByLabel('API key (optional)').fill(GOOD_KEY)
    await page.getByRole('button', { name: 'Connect', exact: true }).click()
    await expect(page.getByText('3 models found: choose one below.')).toBeVisible()
    // Search the list by typing in the model box, pick one.
    await page.getByLabel('Model', { exact: true }).fill('large')
    const list = page.getByRole('group', { name: 'Available models' })
    await expect(list.getByRole('button')).toHaveCount(1)
    await list.getByRole('button', { name: 'fake-large' }).click()
    await expect(page.getByLabel('Model', { exact: true })).toHaveValue('fake-large')
    await page.getByRole('button', { name: 'Test connection' }).click()
    await expect(page.getByText(/The model answered: “OK”/)).toBeVisible()
    await page.getByRole('switch', { name: /Turn on AI/ }).check()
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('AI is on for your organisation')).toBeVisible()

    // Reload: the key is stored but never comes back, in the page or in any API reply.
    await page.reload()
    await expect(page.getByText(/A key is saved \(encrypted\)/)).toBeVisible()
    await expect(page.getByLabel('API key (optional)')).toHaveValue('')
    expect(await page.content()).not.toContain(GOOD_KEY)
    expect(bodies.join('\n')).not.toContain(GOOD_KEY)
    // With the saved key and no typing, Connect still works (same address).
    await page.getByRole('button', { name: 'Connect', exact: true }).click()
    await expect(page.getByText('3 models found: choose one below.')).toBeVisible()
    expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([])

    // Remove the key: it is gone, and it was sent to the provider before it was removed.
    await page.getByRole('button', { name: 'Remove key' }).click()
    await expect(page.getByText('The saved key was removed')).toBeVisible()
    await expect(page.getByRole('button', { name: 'Remove key' })).toHaveCount(0)
    expect(seen.some((l) => l.endsWith(`Bearer ${GOOD_KEY}`))).toBe(true)
  } finally {
    await setAi(page, false)
    await page.context().close()
    server.close()
  }
})

test('the AI usage dashboard opens from the settings, and prices that are not numbers are refused', async ({ browser }) => {
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  await carol.goto('/ai')
  await carol.getByLabel('Default price per million input tokens').fill('abc')
  await carol.getByRole('button', { name: 'Save' }).click()
  await expect(carol.getByText(/plain number/)).toBeVisible()
  await carol.getByRole('link', { name: 'Open the usage dashboard' }).click()
  await expect(carol.getByRole('heading', { name: 'AI usage and cost' })).toBeVisible()
  // A fresh organisation has no use yet: the page says so instead of showing empty charts.
  await expect(carol.getByText(/No AI use in this period|Estimated cost/).first()).toBeVisible()
  await expect(carol.getByRole('combobox', { name: 'Period' })).toBeVisible()
})
