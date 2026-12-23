// Checks the public site is honest: every in-repo doc link on the public pages and in the user guide exists, every anchor has a target,
// and every module-manifest nav entry routes to a registered page file that is not a stub.
// Run from the repo root: node scripts/check-public-site.mjs
import { existsSync, readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'

let bad = 0
const fail = (m) => { bad++; console.error('FAIL', m) }
const web = 'apps/web/src'
const pub = readdirSync(`${web}/screens/public`).filter((f) => /\.tsx?$/.test(f)).map((f) => `${web}/screens/public/${f}`)
const srcFiles = [`${web}/screens/Landing.tsx`, `${web}/screens/auth/install.ts`, ...pub]
const src = srcFiles.map((f) => readFileSync(f, 'utf8')).join('\n')

// 1. links: GitHub blob links, doc('...') helper calls, ADR paths in status.ts and the Docs page lists all resolve to files in this repo;
// "#x" anchors have id="x"; every nav path of the public header has a route in App.tsx.
const docs = new Set([...src.matchAll(/blob\/main\/([\w./-]+)/g)].map((m) => m[1]))
for (const m of src.matchAll(/\bdoc\('([\w./-]+)'\)/g)) docs.add(`docs/${m[1]}`)
for (const m of src.matchAll(/adr: '([\w./-]+)'/g)) docs.add(`docs/${m[1]}`)
for (const m of readFileSync(`${web}/screens/public/Docs.tsx`, 'utf8').matchAll(/^\s*\['([\w./-]+\.md)'/gm)) docs.add(m[1].includes('/') ? `docs/${m[1]}` : `docs/user-guide/${m[1]}`)
for (const f of docs) existsSync(f) ? console.log('ok   doc', f) : fail(`missing doc ${f}`)
const land = readFileSync(`${web}/screens/Landing.tsx`, 'utf8')
for (const [, a] of land.matchAll(/href="#([\w-]+)"/g)) land.includes(`id="${a}"`) ? console.log('ok   anchor #' + a) : fail(`no id for #${a}`)
const app = readFileSync(`${web}/App.tsx`, 'utf8')
for (const [, to] of readFileSync(`${web}/screens/public/Public.tsx`, 'utf8').matchAll(/\{ to: '(\/[\w-]+)'/g)) app.includes(`path="${to}"`) ? console.log('ok   route', to) : fail(`no route for public nav ${to}`)

// 1b. the user guide: every relative link and image resolves (and a #heading exists), and every page is listed in the index.
const slug = (h) => h.toLowerCase().replace(/[^\w\s-]/g, '').trim().replace(/\s+/g, '-')
const guideDir = 'docs/user-guide'
const pages = readdirSync(guideDir).filter((f) => f.endsWith('.md'))
const index = readFileSync(`${guideDir}/README.md`, 'utf8')
for (const pg of pages) {
  if (pg !== 'README.md' && !index.includes(`(${pg})`)) fail(`${guideDir}/${pg} is not linked from the guide index`)
  const text = readFileSync(`${guideDir}/${pg}`, 'utf8')
  for (const [, , target] of text.matchAll(/(!?)\[[^\]]*\]\(([^)\s]+)\)/g).map((m) => [m[0], m[1], m[2]])) {
    if (/^(https?:|mailto:)/.test(target)) continue
    const [path, frag] = target.split('#')
    const file = path ? join(guideDir, path) : `${guideDir}/${pg}`
    if (!existsSync(file)) { fail(`${pg}: link ${target} does not resolve`); continue }
    if (frag && file.endsWith('.md') && !readFileSync(file, 'utf8').split('\n').some((l) => /^#{1,6} /.test(l) && slug(l.replace(/^#+ /, '')) === frag)) fail(`${pg}: no heading #${frag} in ${file}`)
  }
  console.log('ok   guide', pg)
}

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
