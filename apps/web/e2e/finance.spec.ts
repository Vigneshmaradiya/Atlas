import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

// Written but not yet run against the dev stack (ADR 0024: the foundation slice has had no accounting review).
test('a journal entry is drafted by one person, posted by another, then reversed', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  const memo = `e2e ${Date.now()}`
  const today = new Date().toISOString().slice(0, 10)

  // Accounts: the starter chart, if the company has none yet.
  await alice.goto('/accounts')
  await expect(alice.getByRole('heading', { name: 'Accounts' })).toBeVisible()
  const starter = alice.getByRole('button', { name: 'Add starter chart' })
  if (await starter.isVisible().catch(() => false)) await starter.click()
  await expect(alice.getByRole('cell', { name: '1100', exact: true })).toBeVisible()

  // A period covering today, unless one exists.
  await alice.goto('/fiscal-periods')
  if ((await alice.getByRole('row').filter({ hasText: 'Open' }).count()) === 0) {
    await alice.getByRole('button', { name: 'New period' }).click()
    const d = alice.getByRole('dialog')
    await d.getByLabel('Name').fill(`e2e-${Date.now()}`)
    await d.getByLabel('From').fill(`${today.slice(0, 4)}-01-01`)
    await d.getByLabel('To').fill(`${today.slice(0, 4)}-12-31`)
    await d.getByRole('button', { name: 'Add period' }).click()
    await expect(d).toHaveCount(0)
  }

  // Alice drafts a balanced entry; an unbalanced one cannot be saved.
  await alice.goto('/journal-entries/new')
  await alice.getByLabel('Memo').fill(memo)
  await alice.getByLabel('Debit 1').fill('25')
  await alice.getByLabel('Credit 2').fill('20')
  await expect(alice.getByText('Not balanced yet.')).toBeVisible()
  await expect(alice.getByRole('button', { name: 'Save draft' })).toBeDisabled()
  await alice.getByLabel('Credit 2').fill('25')
  await expect(alice.getByText('Balanced.')).toBeVisible()
  await alice.getByRole('button', { name: 'Save draft' }).click()
  await expect(alice.getByRole('heading', { name: /JE-\d+/ })).toBeVisible()
  await expect(alice.getByText('Draft')).toBeVisible()

  // Segregation: the creator is refused, a second person posts.
  await alice.getByRole('button', { name: 'Post' }).click()
  await expect(alice.getByText(/cannot post it/i)).toBeVisible()
  await carol.goto(alice.url())
  await carol.getByRole('button', { name: 'Post' }).click()
  await expect(carol.getByText('Posted').first()).toBeVisible()

  // Trial balance shows the posted amounts.
  await carol.goto('/trial-balance')
  await expect(carol.getByRole('cell', { name: '1100', exact: true })).toBeVisible()

  // Reversal: a linked draft, posted by someone other than its creator.
  await carol.goto(alice.url())
  await carol.getByRole('button', { name: 'Reverse' }).click()
  await expect(carol.getByText('Reverses')).toBeVisible()
  await alice.goto(carol.url())
  await alice.getByRole('button', { name: 'Post' }).click()
  await expect(alice.getByText('Posted').first()).toBeVisible()
})
