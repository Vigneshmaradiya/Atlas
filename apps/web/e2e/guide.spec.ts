import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('a guide panel starts closed, opens on request, and stays open after a reload', async ({ browser }) => {
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  await carol.goto('/currencies')
  const guide = carol.getByRole('region', { name: 'Guide: Currencies' })
  const toggle = guide.getByRole('button', { name: /^Guide: Currencies/ })
  await expect(toggle).toHaveAttribute('aria-expanded', 'false')

  // Open it with the keyboard.
  await toggle.focus()
  await carol.keyboard.press('Enter')
  await expect(toggle).toHaveAttribute('aria-expanded', 'true')
  await expect(guide).toContainText('base currency')

  // The tabs switch what is shown; the example has a button that fills the form without saving it.
  await guide.getByRole('tab', { name: 'Set it up' }).click()
  await expect(guide.getByRole('listitem').first()).toBeVisible()
  await guide.getByRole('tab', { name: 'Example' }).click()
  await guide.getByRole('button', { name: 'Use this example' }).click()
  await expect(carol.getByRole('dialog').getByLabel('Rate', { exact: true })).toHaveValue('0.9215')
  await carol.getByRole('dialog').getByRole('button', { name: 'Cancel' }).click()

  // Hovering the selected tab keeps its label readable (light on dark), it must not turn dark on dark.
  const selected = guide.getByRole('tab', { name: 'Example' })
  const colour = () => selected.evaluate((e) => getComputedStyle(e).color)
  const before = await colour()
  await selected.hover()
  await carol.waitForTimeout(500) // the colour transitions
  expect(await colour()).toBe(before)

  // It stays open for this person after a reload.
  await carol.reload()
  await expect(carol.getByRole('region', { name: 'Guide: Currencies' }).getByRole('button', { name: /^Guide: Currencies/ })).toHaveAttribute('aria-expanded', 'true')

  // Another page's guide is unaffected: still closed.
  await carol.goto('/roles')
  await expect(carol.getByRole('region', { name: 'Guide: Roles' }).getByRole('button', { name: /^Guide: Roles/ })).toHaveAttribute('aria-expanded', 'false')
})

test('the Help page is in the user menu, is searchable, and links to the pages', async ({ browser }) => {
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  await carol.getByRole('button', { name: /^Account menu/ }).click()
  await carol.getByRole('menuitem', { name: 'Help' }).click()
  await expect(carol.getByRole('heading', { name: 'Help', exact: true })).toBeVisible()
  await expect(carol.getByRole('list', { name: 'Getting started in 10 minutes' }).getByRole('listitem')).toHaveCount(9)

  const main = carol.locator('#main')
  await carol.getByLabel('Search help').fill('exchange rate')
  await expect(main.getByRole('link', { name: 'Currencies' })).toBeVisible()
  await expect(main.getByRole('link', { name: 'Roles' })).toHaveCount(0)
  await main.getByRole('link', { name: 'Currencies' }).click()
  await expect(carol.getByRole('heading', { name: 'Currencies', exact: true })).toBeVisible()
})

test('the example on a list page fills the add dialog and saves nothing', async ({ browser }) => {
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  await carol.goto('/users')
  const guide = carol.getByRole('region', { name: 'Guide: Users' })
  await guide.getByRole('button', { name: /^Guide: Users/ }).click()
  await guide.getByRole('tab', { name: 'Example' }).click()
  await guide.getByRole('button', { name: 'Use this example' }).click()
  const dialog = carol.getByRole('dialog')
  await expect(dialog.getByLabel('Full name')).toHaveValue('Marta Keller')
  await expect(dialog.getByLabel('Email')).toHaveValue('marta@acme.example')
  await expect(dialog.getByRole('checkbox', { name: 'storekeeper' })).toBeChecked()
  await dialog.getByRole('button', { name: 'Cancel' }).click()
  await expect(carol.getByRole('cell', { name: 'Marta Keller' })).toHaveCount(0)
})
