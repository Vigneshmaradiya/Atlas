import { expect, test } from '@playwright/test'
import { loginAs, pickCurrency } from './auth.js'

// Multi-currency (ADR 0057). Rates are daily reference rates; nothing here calls the ECB (the fetch is opt-in and never runs in tests).

const PASSWORD = 'a-long-passphrase-for-tests'

test('a new organisation picks its currency from the list, changes its base currency, adds a rate and converts', async ({ page }) => {
  const slug = `fx${Date.now().toString(36)}`
  const company = `Fx ${slug} Ltd`
  await page.goto('/signup')
  await page.getByLabel('Organisation name').fill(company)
  await page.getByLabel('Address').fill(slug)
  await page.getByLabel('Your name').fill('Fay Fx')
  await page.getByLabel('Email').fill(`fay@${slug}.test`)
  await page.getByLabel('Password', { exact: true }).fill(PASSWORD)
  await page.getByRole('button', { name: 'Create organisation' }).click()

  // The wizard's currency is a searchable list: it filters by name as well as by code.
  await expect(page).toHaveURL(/\/setup$/)
  const wizard = page.getByRole('form', { name: 'Set up your organisation' })
  await wizard.getByLabel('Organisation name').fill(company)
  await wizard.getByLabel('Country (2 letters)').fill('GB')
  const box = wizard.getByRole('combobox', { name: 'Currency', exact: true })
  await box.click()
  await box.fill('swiss')
  await expect(page.getByRole('option', { name: /^CHF - Swiss Franc/ })).toBeVisible()
  await pickCurrency(page, 'Currency', 'GBP', wizard)
  await wizard.getByRole('radio').first().check()
  await wizard.getByRole('button', { name: 'Set up my organisation' }).click()
  await expect(wizard).toHaveCount(0)

  // The company's base currency is the one chosen; with nothing posted it can still be changed.
  await page.goto('/currencies')
  await expect(page.getByRole('heading', { name: 'Currencies', level: 1 })).toBeVisible()
  await expect(page.getByText('not real-time').first()).toBeVisible()
  const label = `Base currency of ${company}`
  await expect(page.getByRole('combobox', { name: label, exact: true })).toHaveValue(/^GBP - /)
  await pickCurrency(page, label, 'USD')
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  await expect(page.getByText(`${company} now keeps its books in USD`)).toBeVisible()

  // A manual rate: 1 EUR = 1.2345 USD, then converted back with the converter.
  await page.getByRole('button', { name: 'Add a rate' }).click()
  const dialog = page.getByRole('dialog')
  await dialog.getByLabel('Rate', { exact: true }).fill('1.2345')
  await dialog.getByRole('button', { name: 'Save rate' }).click()
  await expect(page.getByRole('row', { name: /EUR\/USD/ })).toContainText('1 EUR = 1.2345 USD')
  await page.getByRole('button', { name: 'Convert', exact: true }).click()
  await expect(page.getByTestId('conversion-result')).toContainText('123.45 USD')
})

test('a purchase order in a foreign currency shows its worth in the base currency', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  await alice.goto('/currencies')
  await expect(alice.getByRole('heading', { name: 'Currencies', level: 1 })).toBeVisible()

  // A rate by hand: 1 USD = 83.5 INR (the dev organisation keeps its books in INR).
  await alice.getByRole('button', { name: 'Add a rate' }).click()
  const dialog = alice.getByRole('dialog')
  await pickCurrency(alice, 'From currency', 'USD', dialog)
  await pickCurrency(alice, 'To currency', 'INR', dialog)
  await dialog.getByLabel('Rate', { exact: true }).fill('83.5')
  await dialog.getByRole('button', { name: 'Save rate' }).click()
  await expect(alice.getByRole('row', { name: /USD\/INR/ }).first()).toContainText('USD = 83.5')

  // The order is in USD: the rate is the one just added, shown before saving.
  await alice.goto('/purchase-orders/new')
  await alice.getByRole('combobox', { name: 'Supplier' }).click()
  await alice.getByRole('option').last().click()
  await pickCurrency(alice, 'Currency', 'USD')
  await alice.getByLabel(/^Exchange rate/).fill('83.5')
  await alice.getByLabel('Quantity 1').fill('4')
  await alice.getByLabel('Unit price 1').fill('10')
  await alice.getByRole('button', { name: 'Create draft' }).click()
  await expect(alice.getByRole('heading', { name: /PO-\d+ draft/i })).toBeVisible()
  // 4 x 10.00 = 40.00 USD = 3,340.00 INR.
  await expect(alice.getByText('1 USD = 83.5')).toBeVisible()
  await expect(alice.getByText(/3,340\.00/).first()).toBeVisible()
})
