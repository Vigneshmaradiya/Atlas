// Checks the public site is honest: every in-repo doc link on the front page exists, every anchor has a target,
// and every module-manifest nav entry routes to a registered page file that is not a stub.
// Run from the repo root: node scripts/check-public-site.mjs
import { existsSync, readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'

let bad = 0
const fail = (m) => { bad++; console.error('FAIL', m) }
const web = 'apps/web/src'
const land = readFileSync(`${web}/screens/Landing.tsx`, 'utf8')

// 1. links: GitHub blob links resolve to files in this repo; "#x" anchors have id="x".
const blobs = new Set([...(land + readFileSync(`${web}/screens/auth/install.ts`, 'utf8')).matchAll(/blob\/main\/([\w./-]+)/g)].map((m) => m[1]))
for (const f of blobs) existsSync(f) ? console.log('ok   doc', f) : fail(`missing doc ${f}`)
for (const [, a] of land.matchAll(/href="#([\w-]+)"/g)) land.includes(`id="${a}"`) ? console.log('ok   anchor #' + a) : fail(`no id for #${a}`)

// 2. manifests
for (const mod of readdirSync(`${web}/modules`, { withFileTypes: true }).filter((d) => d.isDirectory())) {
  const mf = join(web, 'modules', mod.name, 'manifest.ts')
  if (!existsSync(mf)) continue
  const src = readFileSync(mf, 'utf8')
  const routes = [...src.matchAll(/path: '([^']+)', page: lazy\(\(\) => import\('([^']+)'\)\)/g)]
  const paths = new Set(routes.map((r) => r[1]))
  for (const [, to] of src.matchAll(/\{ to: '([^']+)'/g)) paths.has(to.replace(/^\//, '')) ? console.log(`ok   ${mod.name} nav ${to}`) : fail(`${mod.name}: nav ${to} has no route`)
  for (const [, , page] of routes) {
    const file = ['.tsx', '.ts'].map((e) => join(web, 'modules', mod.name, page + e)).find(existsSync)
    if (!file) { fail(`${mod.name}: page ${page} not found`); continue }
    const t = readFileSync(file, 'utf8')
    if (!/export default/.test(t) || /coming soon|not implemented|\bTODO\b|\bstub\b/i.test(t.replace(/\btodo\b/g, ''))) fail(`${mod.name}: ${page} looks like a stub`)
  }
}
console.log(bad ? `${bad} problem(s)` : 'all good')
process.exit(bad ? 1 : 0)
