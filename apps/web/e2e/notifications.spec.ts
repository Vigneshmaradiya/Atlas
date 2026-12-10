import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('a new order notifies the other approver, approving notifies its creator, and search finds it', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  await alice.goto('/purchase-orders/new')
  await alice.getByLabel('Notes').fill(`notify ${Date.now()}`)
  await alice.getByLabel('Quantity 1').fill('1')
  await alice.getByLabel('Unit price 1').fill('10')
  await alice.getByRole('button', { name: 'Create draft' }).click()
  await expect(alice.getByRole('heading', { name: /PO-\d+ draft/i })).toBeVisible()
  const number = (await alice.getByRole('heading', { level: 1 }).innerText()).match(/PO-\d+/)![0]

  // Carol may decide it, so the bell tells her; Alice, its creator, is not told.
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  await carol.getByRole('button', { name: /^Notifications, \d+ unread$/ }).click()
  const item = carol.getByRole('menu', { name: /^Notifications/ }).getByRole('link', { name: new RegExp(`Purchase order ${number} needs your decision`) })
  await expect(item).toBeVisible()
  await item.click()
  await expect(carol.getByRole('heading', { name: new RegExp(number) })).toBeVisible()
  await carol.getByRole('button', { name: 'Approve' }).click()
  await expect(carol.getByRole('heading', { name: new RegExp(`${number} approved`, 'i') })).toBeVisible()

  // Alice hears back, on the full page and in the "My work" queue on Home.
  await alice.goto('/notifications')
  await expect(alice.getByRole('link', { name: new RegExp(`Purchase order ${number} was approved`) })).toBeVisible()
  await alice.goto('/')
  const mine = alice.getByRole('region', { name: 'My work' })
  await expect(mine.getByRole('link', { name: new RegExp(`Purchase order ${number} was approved`) })).toBeVisible()
  await alice.goto('/notifications')
  await alice.getByRole('button', { name: 'Mark all as read' }).click()
  await expect(alice.getByRole('button', { name: 'Notifications' })).toBeVisible() // no unread count left on the bell

  // The command palette finds the order by number, on the server, and offers quick actions.
  await alice.keyboard.press('Control+k')
  const box = alice.getByRole('combobox', { name: 'Search pages and documents' })
  await box.fill(number)
  const option = alice.getByRole('option', { name: new RegExp(number) })
  await expect(option).toBeVisible()
  await alice.keyboard.press('Enter')
  await expect(alice.getByRole('heading', { name: new RegExp(number) })).toBeVisible()
  await alice.keyboard.press('Control+k')
  await alice.getByRole('combobox', { name: 'Search pages and documents' }).fill('new requisition')
  await expect(alice.getByRole('option', { name: 'New requisition' })).toBeVisible()

  await alice.context().close()
  await carol.context().close()
})

test('Home offers an Apps launchpad and quick create to a user who may open several modules', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  await alice.goto('/')
  const apps = alice.getByRole('region', { name: 'Apps' })
  await expect(apps.getByRole('link', { name: /Purchasing/ })).toBeVisible()
  await expect(alice.getByRole('region', { name: 'Quick create' }).getByRole('link', { name: 'New purchase order' })).toBeVisible()
  await expect(alice.getByRole('region', { name: 'My work' })).toBeVisible()
  await alice.context().close()
})
