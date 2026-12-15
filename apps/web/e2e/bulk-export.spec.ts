import { expect, test } from '@playwright/test'
import { readFileSync } from 'node:fs'
import { loginAs } from './auth.js'

test('select suppliers to deactivate them together, and export the filtered list as CSV', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  const stamp = `BX${Date.now()}`
  await page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Suppliers' }).click()
  for (const n of ['A', 'B']) {
    await page.getByRole('button', { name: 'Add supplier' }).first().click()
    await page.getByLabel('Code').fill(`${stamp}${n}`)
    await page.getByLabel('Name').fill(n === 'A' ? `=cmd ${stamp} A` : `Bulk, "quoted" ${stamp} B`)
    await page.getByRole('button', { name: 'Add supplier' }).last().click()
    await expect(page.getByRole('dialog')).toHaveCount(0)
  }
  await page.getByRole('searchbox', { name: 'Search suppliers' }).fill(stamp)
  await page.keyboard.press('Enter')
  await expect(page.getByRole('row')).toHaveCount(3) // header and the two

  // Export: only what matches the search, formulas defused, commas and quotes kept inside their cell.
  const download = page.waitForEvent('download')
  await page.getByRole('button', { name: 'Export' }).click()
  const file = await (await download).path()
  const csv = readFileSync(file, 'utf8')
  expect(csv.startsWith('﻿Code,Name')).toBe(true)
  expect(csv).toContain(`${stamp}A,'=cmd ${stamp} A`)
  expect(csv).toContain(`${stamp}B,"Bulk, ""quoted"" ${stamp} B"`)
  expect(csv.trim().split('\r\n')).toHaveLength(3)
  expect(csv).not.toContain('STEELCO') // the export carries the search that was applied, never a stale unfiltered list
  expect(csv).not.toContain('Actions')

  // Bulk: select both, deactivate, and the selection bar goes away.
  await page.getByRole('checkbox', { name: 'Select all rows on this page' }).check()
  const bar = page.getByRole('region', { name: 'Selected rows' })
  await expect(bar).toContainText('2 selected')
  await bar.getByRole('button', { name: 'Deactivate' }).click()
  await expect(bar).toHaveCount(0)
  for (const r of await page.getByRole('row').all()) if ((await r.textContent())?.includes(stamp)) await expect(r).toContainText('Inactive')
  await page.context().close()
})
