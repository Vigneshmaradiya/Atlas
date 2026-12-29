# 0044: A hand-written static site for search engines and AI assistants

Status: accepted. Builds on ADR 0010 (Next.js web app), 0016 (free local checks) and 0043 (free hosting kit). Built: `site/`, `llms.txt`, `llms-full.txt`,
`CITATION.cff`, `codemeta.json`, `scripts/check-site.mjs`, `.github/workflows/pages.yml`.

## Context

The web app is a client-side single-page app: a crawler that does not run JavaScript sees an empty shell, and its public pages (front page, Product, Roadmap, Docs)
exist only inside that app. The repository is private today, so nothing here can be indexed until the owner makes it public; this decision only prepares the ground.
Nothing in it can promise ranking or traffic.

## Decision

- **A separate `site/` folder of plain HTML and CSS**: four pages (home, what works, run it, contribute), a 404, `sitemap.xml`, `robots.txt`, `llms.txt`, `llms-full.txt`
  and four screenshots already in the repository. No JavaScript, no build step, no new dependency, system fonts. Each page has a title, description, canonical address,
  Open Graph and Twitter tags; the home page has `SoftwareApplication` JSON-LD with the licence and a price of 0.
- **Hand-written, not generated.** A generator (Astro, Eleventy, a script rendering the markdown) would add a dependency or a build to keep working for five short pages.
  Deeper documentation stays in the repository, where GitHub renders it; the site links to it. Revisit when the site needs more than about ten pages.
- **Facts are copied, not invented.** The wording comes from the README (status, module table); where a page says "working" or "foundation" it uses the README's definitions.
  When the README changes, the site pages change in the same pull request.
- **One placeholder address.** The default is the address GitHub Pages would give this repository; `scripts/site-set-base.sh` rewrites it when the real address is known.
- **`scripts/check-site.mjs`** (Node, no packages) checks the tags, links, sitemap, JSON-LD and that `site/llms*.txt` match the root files (`scripts/site-sync.sh`).
- **Publishing**: `.github/workflows/pages.yml` deploys `site/` to GitHub Pages, skipped while the repository is private. Cloudflare Pages works too (project root `site`, no build);
  `docs/deploy/cloudflare-pages.md` is about the web app, a different thing.
- **robots.txt allows everyone**, including the common AI crawlers by name. That is a choice to be quotable, not a requirement; the owner can change it.

## Costs and what is not done

- On a GitHub Pages project address (`user.github.io/atlas/`) `robots.txt`, `sitemap.xml` and `llms.txt` are not at the host root, so crawlers ignore them there; use a custom domain, or submit the sitemap in Search Console and Bing Webmaster Tools.
- The site's text can drift from the README. The checker does not compare prose.
- Demo screenshots are shared with the web app's front page (copied into `site/img/`); a changed screenshot must be copied again.
- Action versions in `pages.yml` are major tags, unverified, and the workflow has not run. Search ranking and AI answers are outside our control and untested.
- No analytics, no cookies, no forms: nothing to consent to.
