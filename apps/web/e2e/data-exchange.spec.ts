import { expect, test } from '@playwright/test'
import { readFileSync } from 'node:fs'
import { loginAs } from './auth.js'

// Written against the dev admin user (alice has every permission). Not yet run.
test('cost centres are imported from CSV and the suppliers export downloads with formulas defused', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const stamp = Date.now().toString().slice(-8)

  await alice.goto('/imports')
  await alice.getByLabel('Data', { exact: true }).selectOption('cost-centres')
  await expect(alice.getByText(/A parent cost centre must be listed earlier/)).toBeVisible()
  await alice.getByLabel('Or paste it here (first line is the header)').fill(
    `code,name,parent_code\nX${stamp},Imported ${stamp},\nY${stamp},Child ${stamp},X${stamp}\n`)
  await alice.getByRole('button', { name: 'Check file' }).click()
  await expect(alice.getByText('No problems found')).toBeVisible()
  await alice.getByRole('button', { name: /Import 2 rows/ }).click()
  await expect(alice.getByText('Import complete')).toBeVisible()

  // A supplier whose name would run as a formula, then export it.
  await alice.goto('/imports')
  await alice.getByLabel('Or paste it here (first line is the header)').fill(`code,name\nEX${stamp},=cmd ${stamp}\n`)
  await alice.getByRole('button', { name: 'Check file' }).click()
  await alice.getByRole('button', { name: /Import 1 rows/ }).click()
  await expect(alice.getByText('Import complete')).toBeVisible()

  await alice.goto('/data')
  await expect(alice.getByRole('table', { name: 'Available exports' })).toBeVisible()
  const download = alice.waitForEvent('download')
  await alice.getByRole('button', { name: 'Export Suppliers as CSV' }).click()
  const csv = readFileSync(await (await download).path(), 'utf8')
  expect(csv.startsWith('﻿code,name')).toBe(true)
  expect(csv).toContain(`EX${stamp},'=cmd ${stamp}`)
  await alice.context().close()
})
