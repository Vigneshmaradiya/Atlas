# The GitHub profile of Atlas: description, topics, social image, Pages

Instructions and the exact text for the repository page, so that people (and search engines) see the same honest summary everywhere.
**The repository is private today and stays private until the owner decides** ([going-public.md](../operations/going-public.md) is the owner's checklist; nothing here changes visibility).
Descriptions, topics and the social image can be set while the repository is private, but nobody outside sees or indexes them until it is public.

`scripts/github-setup.sh` applies the text and labels below with the `gh` CLI. It is a dry run unless given `--apply`, and it never changes visibility.

## Description (the "About" line)

One line, 213 characters (GitHub allows 350):

> Open-source, self-hosted ERP: purchasing, stock, sales, finance, controlling and manufacturing on one auditable record. Rust (Axum, SQLx) API, PostgreSQL row-level security, React web app. Early stage. Apache-2.0.

It says what it is, the stack and the status in plain words. It makes no claim about being "complete", "production-ready" or a replacement for any other product.

## Website

The site in `site/` once published ([ADR 0044](../decisions/0044-static-public-site.md)). The script's default, `https://vigneshmaradiya.github.io/atlas/`, is only where GitHub Pages
would serve it; if you use another address run `scripts/site-set-base.sh <address> --apply` and `HOMEPAGE=<address> scripts/github-setup.sh --apply`.

## Topics (18; GitHub allows 20)

`erp` `open-source-erp` `self-hosted` `rust` `axum` `sqlx` `postgresql` `multi-tenant` `row-level-security` `inventory-management` `accounting` `procurement` `manufacturing` `business-software` `docker-compose` `nextjs` `react` `typescript`

Chosen for what is true of the code, not for popularity. Add `hacktoberfest` only if you intend to take part in it and label issues accordingly.

## Social preview image

`docs/assets/social-preview.png`: 1280 x 640, under 1 MB, made from the site's design and a real screenshot on demo data (source: `docs/assets/social-preview.html`).

Upload (GitHub has no supported command for this): repository **Settings > General > Social preview > Edit > Upload an image**, choose the PNG.
Check it by pasting the repository link into a chat or social post draft (do not publish it).

Regenerate after a design change (any headless browser works; this is what was used):

```sh
agent-browser set viewport 1280 640
agent-browser open "file://$PWD/docs/assets/social-preview.html"
agent-browser screenshot docs/assets/social-preview.png
cp docs/assets/social-preview.png site/social-preview.png
```

## Labels

`scripts/github-setup.sh` creates: `good first issue`, `help wanted`, `question`, `type: bug`, `type: feature`, `type: docs`, `type: test`, `type: design`,
`type: chore`, `area: web`, `area: api`, `security`, `breaking`, `skip-changelog`. The issue templates and `.github/release.yml` already use `type: bug`, `type: feature`, `type: docs`, `security`, `breaking` and `skip-changelog`.

## Discussions

Turn on **Settings > General > Features > Discussions** (the script does too). Suggested categories: **Announcements** (maintainers only), **Q&A** (answerable), **Ideas**, **Show and tell**.
Pin two discussions: "Start here: what Atlas is, its status, and how to try it" (link the README and quickstart) and "Roadmap and what we will not claim" (link [roadmap.md](../strategy/roadmap.md)).
The issue-template chooser already points questions to Discussions.

## GitHub Pages

1. Settings > Pages > **Build and deployment > Source: GitHub Actions**. The workflow `.github/workflows/pages.yml` then publishes `site/` on every push to `main` that touches it (it is skipped while the repository is private, like the other workflows; it can also be run by hand from the Actions tab).
2. Wait for the first run; the address appears in the run summary and under Settings > Pages. If it differs from the placeholder, run `scripts/site-set-base.sh` (see above) and merge the change.
3. Optional custom domain: Settings > Pages > Custom domain, then the DNS record GitHub shows.
4. Cloudflare Pages works as well: project root directory `site`, no build command, output directory `.` (the web application's own Cloudflare setup is a different thing: [cloudflare-pages.md](../deploy/cloudflare-pages.md)).
5. **Project address caveat.** On `user.github.io/atlas/` the files `robots.txt`, `sitemap.xml` and `llms.txt` are not at the host root, so crawlers ignore them there. Use a custom domain (step 3), or submit the sitemap in Search Console.
6. Search engines: after it is live you may add the site to Google Search Console and Bing Webmaster Tools and submit `sitemap.xml`. That speeds discovery; it does not guarantee any ranking.

## After the first tag

There is no tagged release yet, so `CITATION.cff`, `codemeta.json` and the JSON-LD in `site/index.html` carry no version. Add it to all three with the first tag.

## What this does not do

It does not make the repository public, create issues, post anywhere, or promise visibility. Search ranking, AI assistants' answers and star counts are outside the project's control.
