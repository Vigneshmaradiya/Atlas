// Checks the static site in site/ (no dependencies): every page has a title, description, canonical, Open Graph and Twitter tags, one h1,
// alt text on images, parseable JSON-LD on the home page; every relative link and image resolves; the sitemap lists real pages and matches
// the canonicals; robots.txt names the sitemap; site/llms*.txt are in step with the repository root (scripts/site-sync.sh).
// Run from the repo root: node scripts/check-site.mjs
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { execFileSync } from 'node:child_process'

let bad = 0
const fail = (m) => { bad++; console.error('FAIL', m) }
const ok = (m) => console.log('ok  ', m)
const site = 'site'
const pages = readdirSync(site).filter((f) => f.endsWith('.html'))
const sitemap = readFileSync(`${site}/sitemap.xml`, 'utf8')
const locs = [...sitemap.matchAll(/<loc>([^<]+)<\/loc>/g)].map((m) => m[1])
const base = locs[0].replace(/\/$/, '')

for (const p of pages) {
  const html = readFileSync(`${site}/${p}`, 'utf8')
  const tag = (re) => re.test(html)
  if (!tag(/<html lang="[a-z-]+"/)) fail(`${p}: no lang`)
  if (!tag(/<meta name="viewport"/)) fail(`${p}: no viewport`)
  if (!tag(/<title>[^<]{10,}<\/title>/)) fail(`${p}: title missing or too short`)
  if (p !== '404.html') {
    const d = html.match(/<meta name="description" content="([^"]+)"/)
    if (!d || d[1].length < 50 || d[1].length > 200) fail(`${p}: meta description missing or not 50-200 chars (${d ? d[1].length : 0})`)
    const c = html.match(/<link rel="canonical" href="([^"]+)"/)
    if (!c) fail(`${p}: no canonical`)
    else {
      const rel = c[1].replace(base, '')
      if (!c[1].startsWith(base)) fail(`${p}: canonical ${c[1]} is not under the sitemap base ${base}`)
      if (!locs.includes(c[1])) fail(`${p}: canonical ${c[1]} is not in sitemap.xml`)
      const file = rel === '/' || rel === '' ? 'index.html' : rel.slice(1)
      if (file !== p) fail(`${p}: canonical points to ${file}`)
    }
    for (const t of ['og:title', 'og:description', 'og:url', 'og:image']) if (!tag(new RegExp(`property="${t}"`))) fail(`${p}: missing ${t}`)
    if (!tag(/name="twitter:card"/)) fail(`${p}: missing twitter:card`)
    if ((html.match(/<h1[ >]/g) || []).length !== 1) fail(`${p}: needs exactly one h1`)
    if (!tag(/<main[ >]/)) fail(`${p}: no main landmark`)
  }
  for (const m of html.matchAll(/<img\b[^>]*>/g)) if (!/\balt="/.test(m[0])) fail(`${p}: image without alt: ${m[0].slice(0, 80)}`)
  for (const m of html.matchAll(/<script type="application\/ld\+json">([\s\S]*?)<\/script>/g)) {
    try { const j = JSON.parse(m[1]); if (j['@type'] !== 'SoftwareApplication') fail(`${p}: JSON-LD type ${j['@type']}`) } catch (e) { fail(`${p}: JSON-LD does not parse: ${e.message}`) }
  }
  if (p === 'index.html' && !/application\/ld\+json/.test(html)) fail('index.html: no JSON-LD')
  for (const m of html.matchAll(/\b(?:href|src)="([^"#]*)(#[^"]*)?"/g)) {
    const t = m[1]
    if (!t || /^(https?:|mailto:|\/\/)/.test(t)) continue
    const f = t === './' ? `${site}/index.html` : join(site, t)
    if (!existsSync(f)) fail(`${p}: ${t} does not resolve`)
  }
  ok(`page ${p}`)
}
for (const l of locs) {
  const rel = l.replace(base, '')
  const f = rel === '/' || rel === '' ? 'index.html' : rel.slice(1)
  existsSync(join(site, f)) ? ok(`sitemap ${l}`) : fail(`sitemap lists ${l} but site/${f} does not exist`)
}
const robots = readFileSync(`${site}/robots.txt`, 'utf8')
robots.includes(`Sitemap: ${base}/sitemap.xml`) ? ok('robots.txt names the sitemap') : fail('robots.txt does not name the sitemap')
if (/^Disallow:\s*\S/m.test(robots)) fail('robots.txt disallows something; the site is meant to be fully crawlable')
for (const f of ['llms.txt', 'llms-full.txt']) if (!existsSync(`${site}/${f}`)) fail(`site/${f} missing`)
// social image: referenced by every page; checked only when it has been generated
if (!existsSync(`${site}/social-preview.png`)) fail('site/social-preview.png missing (copy docs/assets/social-preview.png)')
else if (statSync(`${site}/social-preview.png`).size > 1_000_000) fail('social-preview.png is over 1 MB')

// llms files in step: regenerate into a temporary folder and compare; nothing in the repository is modified.
const tmp = mkdtempSync(join(tmpdir(), 'atlas-site-'))
try {
  execFileSync('bash', ['scripts/site-sync.sh', tmp], { stdio: 'ignore' })
  for (const f of ['llms.txt', 'llms-full.txt']) {
    if (readFileSync(`${site}/${f}`, 'utf8') !== readFileSync(join(tmp, f), 'utf8')) fail(`site/${f} is out of date: run scripts/site-sync.sh`)
    else ok(`site/${f} in step with the root file`)
  }
} finally { rmSync(tmp, { recursive: true, force: true }) }
console.log(bad ? `\n${bad} problem(s)` : '\nsite OK')
process.exit(bad ? 1 : 0)
