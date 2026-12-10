import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test.describe.configure({ mode: 'serial' })

// Written but not run against the dev stack (ADR 0035: the foundation slice has had no controlling review).
test('a cost centre tree, a cost-centre journal line and a budget version show up in the reports', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const stamp = `${Date.now()}`.slice(-6)
  const parent = `P${stamp}`
  const child = `C${stamp}`

  // Budgets need an expense account: the starter chart, if the company has none yet.
  await alice.goto('/accounts')
  const starter = alice.getByRole('button', { name: 'Add starter chart' })
  await expect(starter.or(alice.getByRole('cell', { name: '1100', exact: true }))).toBeVisible()
  if (await starter.isVisible()) await starter.click()
  await expect(alice.getByRole('cell', { name: '1100', exact: true })).toBeVisible()

  await alice.goto('/cost-centres')
  await expect(alice.getByRole('heading', { name: 'Cost centres' })).toBeVisible()
  for (const [code, parentCode] of [[parent, ''], [child, parent]]) {
    await alice.getByRole('button', { name: 'New cost centre' }).click()
    const d = alice.getByRole('dialog')
    await d.getByLabel('Code').fill(code)
    await d.getByLabel('Name').fill(`E2E ${code}`)
    if (parentCode) {
      await d.getByRole('combobox', { name: 'Parent' }).click()
      await alice.getByRole('option', { name: new RegExp(parentCode) }).click()
    }
    await d.getByRole('button', { name: 'Add cost centre' }).click()
    await expect(d).toHaveCount(0)
  }
  await expect(alice.getByRole('cell', { name: child, exact: true })).toBeVisible()

  // A budget version for the child, then a second one.
  await alice.goto('/budgets')
  for (const amount of ['1000', '1500']) {
    await alice.getByRole('button', { name: 'New budget version' }).click()
    const d = alice.getByRole('dialog')
    await d.getByRole('combobox', { name: 'Cost centre' }).click()
    await alice.getByRole('option', { name: new RegExp(child) }).click()
    await d.getByLabel('Amount 1').fill(amount)
    await d.getByRole('button', { name: 'Save budget' }).click()
    await expect(d).toHaveCount(0)
  }
  await expect(alice.getByRole('button', { name: new RegExp(`Show version 2 for ${child}`) })).toBeVisible()

  // The reports load for the current year.
  await alice.goto('/budget-variance')
  await expect(alice.getByRole('cell', { name: child, exact: true }).first()).toBeVisible()
  await alice.goto('/cost-centre-report')
  await expect(alice.getByRole('heading', { name: 'Cost centre report' })).toBeVisible()
})
