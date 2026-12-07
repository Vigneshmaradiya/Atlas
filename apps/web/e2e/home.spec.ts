import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('Home lists what you opened lately, and an approver sees their own decisions waiting', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  await alice.goto('/purchase-orders/new')
  await alice.getByLabel('Notes').fill(`home ${Date.now()}`)
  await alice.getByLabel('Quantity 1').fill('1')
  await alice.getByLabel('Unit price 1').fill('10')
  await alice.getByRole('button', { name: 'Create draft' }).click()
  await expect(alice.getByRole('heading', { name: /PO-\d+ draft/i })).toBeVisible()
  const number = (await alice.getByRole('heading', { level: 1 }).innerText()).match(/PO-\d+/)![0]
  await expect(alice.getByRole('navigation', { name: 'Breadcrumb' })).toContainText(number) // the crumb has the name, so it is remembered

  await alice.getByRole('navigation', { name: 'Breadcrumb' }).getByRole('link', { name: 'Home' }).click()
  await expect(alice.getByRole('region', { name: 'Recently opened' }).getByRole('link', { name: new RegExp(number) })).toBeVisible()
  // Alice may approve, but never her own order, so it is not in her list of decisions.
  const mine = alice.getByRole('region', { name: 'Waiting for your decision' })
  await expect(mine).toBeVisible()
  await expect(mine.getByRole('link', { name: number })).toHaveCount(0)

  const carol = await loginAs(browser, 'carol', 'carol-dev')
  await expect(carol.getByRole('region', { name: 'Waiting for your decision' }).getByRole('link', { name: number })).toBeVisible()
  await alice.context().close()
  await carol.context().close()
})
