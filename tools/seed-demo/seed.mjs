#!/usr/bin/env node
// Atlas demo-data seeder. Drives the RUNNING dev API through its real endpoints (never SQL), so every business rule, legal
// number, audit entry and ledger hash-chain link is produced by the system itself. It only ADDS records and is a no-op the
// second time (a disabled webhook endpoint is the marker, written last). See docs/development/local-setup.md.
//
//   node tools/seed-demo/seed.mjs                run everything (no-op when the marker exists)
//   node tools/seed-demo/seed.mjs --only a,b    run just those phases (resume after a stop); writes no marker
import { ApiError, get, post, patch, log, counts, requestCount, BASE, DEMO_PASSWORD } from './lib.mjs'
import * as P from './phases.mjs'
import * as Hs from './history.mjs'
import * as Sim from './simulate.mjs'
import * as Fin from './finale.mjs'

const MARKER_URL = 'https://demo-seed.invalid/atlas'
const MARKER = 'seed-demo v1: demo data loaded (disabled, never called)'

// --finish: after resuming a stopped run by hand, close the periods, run the self-check and write the marker.
const arg = (name) => (process.argv.includes(name) ? process.argv[process.argv.indexOf(name) + 1] : null)
const flag = (name) => process.argv.includes(name)
const HISTORY_MARKER = 'seed-demo v2 (history): twelve months of demo history loaded (disabled, never called)'
const finish = process.argv.includes('--finish')
const only = finish ? ['close'] : process.argv.includes('--only') ? process.argv[process.argv.indexOf('--only') + 1].split(',') : null

// --history / --fresh-tenant: twelve months of believable documents, backdated through the API. Needs a ledger with no entries.
async function history() {
  const ctx = { companyName: arg('--company') }
  if (flag('--fresh-tenant')) {
    const slug = (arg('--slug') ?? `demo-${new Date().toISOString().slice(2, 10).replaceAll('-', '')}`).toLowerCase()
    if (!/^[a-z0-9][a-z0-9-]{1,38}[a-z0-9]$/.test(slug)) throw new Error('--slug: 3-40 lowercase letters, digits and hyphens')
    const name = arg('--name') ?? 'Larkspur Industrial'
    Hs.retarget(slug)
    ctx.slug = slug
    ctx.companyName = `${name} Pvt Ltd`
    log(`Making a new organisation "${name}" at ${BASE} (address ${slug}, administrator alice@${slug}.test)`)
    const s = await Hs.signUp({ organisation: name, slug, adminName: 'Alice Fernandes', email: `alice@${slug}.test` })
    await Hs.setUpOrganisation('alice', s.token, ctx.companyName, 'manufacturing')
  } else {
    ctx.slug = arg('--slug') ?? 'acme'
    const me = await get('alice', '/me')
    log(`Seeding the history into "${me.tenant_name}" at ${BASE} as ${me.email}`)
    const hooks = await get('alice', '/webhook-endpoints')
    if (hooks.some((h) => h.description?.startsWith('seed-demo'))) { log('Demo data is already loaded in this organisation (marker found). Nothing was changed. For another copy use --fresh-tenant.'); return }
    const entries = await get('alice', '/journal-entries?limit=1')
    if (entries.total > 0 || entries.items?.length) throw new Error('This organisation already has journal entries. The ledger is append-only, so history cannot be added underneath them: use --fresh-tenant to seed a brand-new organisation.')
  }
  await Hs.load(ctx)
  const steps = [...Hs.PHASES, ['simulate', Sim.simulate], ['revaluation', Fin.revaluation], ['budgets', Fin.budgets], ['reorder', Fin.reorderLevels],
    ['requisitions', Fin.requisitionsAndQuotes], ['approvals', Fin.pendingApprovals], ['admin', Fin.admin], ['partner', Fin.partner], ['close', Fin.closePeriods], ['check', Fin.selfCheck]]
  for (const [name, fn] of steps) {
    const before = requestCount()
    log(`\n== ${name}`)
    await Hs.load(ctx)
    await fn(ctx)
    log(`   (${requestCount() - before} requests)`)
  }
  const hook = await post('alice', '/webhook-endpoints', { url: MARKER_URL, description: HISTORY_MARKER, event_types: ['purchase_order.approved'] })
  await patch('alice', `/webhook-endpoints/${hook.id ?? hook.endpoint?.id}`, { active: false })
  log('\nCreated:')
  for (const [k, v] of Object.entries(counts)) log(`  ${String(v).padStart(4)}  ${k}`)
  log(`\nDone in ${requestCount()} requests. ${flag('--fresh-tenant') ? `Sign in as alice@${ctx.slug}.test or carol@${ctx.slug}.test (both administrators), password "${DEMO_PASSWORD}"; the other people use the same password.` : 'Sign in as alice@acme.test / alice-dev or carol@acme.test / carol-dev; the people the seed added use "' + DEMO_PASSWORD + '".'}`)
}

async function main() {
  if (flag('--reset-demo')) throw new Error('--reset-demo is not offered: the demo posts journal entries, ledgers are append-only and hash-chained, so nothing can be deleted without breaking the chain. Seed a brand-new organisation instead: ./scripts/seed-demo.sh --fresh-tenant (docs/development/local-setup.md, "Demo data").')
  try { await fetch(BASE + '/livez') } catch { throw new Error(`the API is not reachable at ${BASE}; start it first (docs/development/local-setup.md)`) }
  if (flag('--history') || flag('--fresh-tenant')) return history()
  const me = await get('alice', '/me')
  log(`Seeding organisation "${me.tenant_name}" at ${BASE} as ${me.email}`)
  const hooks = await get('alice', '/webhook-endpoints')
  if ((!only || finish) && hooks.some((h) => h.description === MARKER)) {
    log('Demo data is already loaded (marker found: a disabled webhook endpoint). Nothing to do; nothing was changed.')
    return
  }
  if (!only) {
    const entries = await get('alice', '/journal-entries?limit=1')
    if (entries.total > 0 || entries.items?.length) throw new Error('This organisation already has journal entries but no demo marker. Refusing to guess: the demo seed is for a ledger that has not been used yet. (Resume a stopped run with --only <phase>.)')
  }
  const ctx = {}
  for (const [name, fn] of P.PHASES) {
    if (only && !only.includes(name)) continue
    const before = requestCount()
    log(`\n== ${name}`)
    await fn(ctx)
    log(`   (${requestCount() - before} requests)`)
  }
  if (!only || finish) {
    await P.selfCheck(ctx)
    const hook = await post('alice', '/webhook-endpoints', { url: MARKER_URL, description: MARKER, event_types: ['purchase_order.approved'] })
    await patch('alice', `/webhook-endpoints/${hook.id ?? hook.endpoint?.id}`, { active: false })
    log('\nMarker written.')
  }
  log('\nCreated:')
  for (const [k, v] of Object.entries(counts)) log(`  ${String(v).padStart(4)}  ${k}`)
  log(`\nDone in ${requestCount()} requests. Sign in as carol@acme.test / carol-dev (admin), or as any person the seed added with "${DEMO_PASSWORD}".`)
}

main().catch((e) => {
  console.error(`\nSTOPPED: ${e.message}`)
  if (e instanceof ApiError) console.error('(Stopped on purpose, nothing is skipped silently. Records made so far stay; fix the cause, then resume with --only <phase>.)')
  process.exit(1)
})
