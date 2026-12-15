#!/usr/bin/env node
// Atlas demo-data seeder. Drives the RUNNING dev API through its real endpoints (never SQL), so every business rule, legal
// number, audit entry and ledger hash-chain link is produced by the system itself. It only ADDS records and is a no-op the
// second time (a disabled webhook endpoint is the marker, written last). See docs/development/local-setup.md.
//
//   node tools/seed-demo/seed.mjs                run everything (no-op when the marker exists)
//   node tools/seed-demo/seed.mjs --only a,b    run just those phases (resume after a stop); writes no marker
import { ApiError, get, post, patch, log, counts, requestCount, BASE, DEMO_PASSWORD } from './lib.mjs'
import * as P from './phases.mjs'

const MARKER_URL = 'https://demo-seed.invalid/atlas'
const MARKER = 'seed-demo v1: demo data loaded (disabled, never called)'

// --finish: after resuming a stopped run by hand, close the periods, run the self-check and write the marker.
const finish = process.argv.includes('--finish')
const only = finish ? ['close'] : process.argv.includes('--only') ? process.argv[process.argv.indexOf('--only') + 1].split(',') : null

async function main() {
  try { await fetch(BASE + '/livez') } catch { throw new Error(`the API is not reachable at ${BASE}; start it first (docs/development/local-setup.md)`) }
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
