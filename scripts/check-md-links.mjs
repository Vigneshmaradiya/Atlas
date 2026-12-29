// Checks that every relative link and image in the given markdown files resolves to a file in the repository, and that a #fragment
// names a real heading in the target markdown file. External links are not fetched.
// Run from the repo root: node scripts/check-md-links.mjs README.md docs/index.md ...
import { existsSync, readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

const slug = (h) => h.toLowerCase().replace(/[^\w\s-]/g, '').trim().replace(/\s+/g, '-')
let bad = 0, n = 0
for (const file of process.argv.slice(2)) {
  // links inside fenced code blocks are examples, not links
  const text = readFileSync(file, 'utf8').replace(/```[\s\S]*?```/g, '')
  for (const m of text.matchAll(/!?\[[^\]]*\]\(([^)\s]+)(?:\s+"[^"]*")?\)/g)) {
    const target = m[1]
    if (/^(https?:|mailto:|tel:)/.test(target)) continue
    n++
    const [path, frag] = target.split('#')
    const f = path ? join(dirname(file), path) : file
    if (!existsSync(f)) { bad++; console.error(`FAIL ${file}: ${target} does not resolve`); continue }
    if (frag && f.endsWith('.md')) {
      const heads = readFileSync(f, 'utf8').split('\n').filter((l) => /^#{1,6} /.test(l)).map((l) => slug(l.replace(/^#+ /, '')))
      if (!heads.includes(frag)) { bad++; console.error(`FAIL ${file}: no heading #${frag} in ${f}`) }
    }
  }
}
console.log(bad ? `${bad} broken of ${n} relative links` : `all ${n} relative links resolve`)
process.exit(bad ? 1 : 0)
