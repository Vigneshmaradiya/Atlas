# Launch kit: telling people about Atlas, honestly

For the owner, for after the repository is public (visibility is changed only by the owner; see [going-public.md](../operations/going-public.md), which this
page never asks anyone to run). Nothing here promises stars, rankings or users. Every rule below was read on **2026-12-26** from the page named next to it; community rules change,
so open the source again on the day you post. Where I could not read the official page, it says **UNVERIFIED**.

## Ground rules

- **Say what is true.** Atlas is early, not yet declared ready for production, and no expert has reviewed its finance rules ([README](../../README.md)). Lead with that; it is what makes the rest believable.
- **Never ask for votes, stars or comments.** Do not ask friends, colleagues or groups to upvote, star or "support the launch". Hacker News calls it "not ok" and Product Hunt treats asking for upvotes as against its policies. Do not buy, trade or fake stars, reviews or users.
- **Post once per venue, by yourself, and stay for the replies.** No cross-posting the same text everywhere on the same hour, no throwaway accounts, no automation.
- **Write your own posts.** The drafts below are starting points to rewrite in your voice. awesome-selfhosted bans machine-generated submissions outright (below).
- **No invented numbers.** The only figures you may quote are ones you measured. The README lists what works; do not add benchmarks, user counts or comparisons you have not run.

## Before the first post (the checklist)

- [ ] The repository is public, and you re-read [going-public.md](../operations/going-public.md) first (that file is the owner's own checklist; nobody else runs it).
- [ ] A tagged release exists (`v0.1.0`; the CHANGELOG says there has been none). awesome-selfhosted requires one.
- [ ] Someone who has never seen Atlas ran `./scripts/quickstart.sh` from a clean clone and it worked, or you fixed what broke.
- [ ] A try-it path exists that needs no sign-up: the quickstart, the Codespaces badge or a hosted demo ([deploy for free](../deploy/deploy-for-free.md)). Hacker News asks for this.
- [ ] README top screen reads well to a stranger; the site is live ([ADR 0044](../decisions/0044-static-public-site.md)); the GitHub description, topics and social image are set ([github-profile.md](github-profile.md)).
- [ ] Discussions are on, the [starter issues](starter-issues.md) are created, and you can answer issues within a day for the first two weeks.

## What each venue accepts

| Venue | Fits | Does not fit | Source |
| --- | --- | --- | --- |
| Hacker News, Show HN | Something people can run, non-trivial, that you built and can discuss; early work is welcome | Landing pages, sign-up pages, "work that isn't ready for users to try"; asking for votes | [Show HN guidelines](https://news.ycombinator.com/showhn.html) |
| awesome-selfhosted | Free software you can host, first released more than 4 months ago, tagged release, working install instructions, actively maintained | Anything younger than 4 months, no tagged release, cloud-provider lock-in, machine-generated submissions | [CONTRIBUTING](https://github.com/awesome-selfhosted/awesome-selfhosted-data/blob/master/CONTRIBUTING.md) |
| awesome-rust | Rust projects that are "valuable to people trying to get things done in Rust" with at least 50 GitHub stars or 2000 crates.io downloads or an equivalent popularity measure | Fewer stars with no other evidence | [CONTRIBUTING](https://github.com/rust-unofficial/awesome-rust/blob/main/CONTRIBUTING.md) |
| r/selfhosted | Content "must involve a self-hosted application, service, website"; open-source project announcements appear regularly | Spammy self-promotion; hosting providers linking their products. **UNVERIFIED**: the official wiki could not be fetched, only a mirror; read the live rules and sidebar | [rules mirror](https://axebps-redlib.hf.space/r/selfhosted/wiki/rules) |
| r/rust | Self-promotion is allowed but limited; the subreddit follows the Rust code of conduct. **UNVERIFIED** in detail (mirror only); ask the moderators if unsure | Commercial promotion faces a high bar | [rules mirror](https://axebps-redlib.hf.space/r/rust/wiki/rules) |
| Product Hunt | A launch where you ask for feedback and comments | Asking for upvotes, contests rewarding upvotes, mass-messaging for votes, incentives for votes; paying a hunter. Breaking them can get a product unfeatured or the maker banned | [Sharing your launch](https://www.producthunt.com/launch/sharing-your-launch), [launch guide](https://www.producthunt.com/launch/before-launch) |
| dev.to | An article that teaches something and is "on-topic, of high-quality, and not designed primarily for promotion" (quoted second-hand in a community comment; the official page was not read: **UNVERIFIED**) | A pure advertisement; link-only posts | [dev.to help: spam and abuse](https://dev.to/help/spam-and-abuse) |

Product Hunt is the weakest fit: it favours consumer and commercial products, and an early-stage self-hosted ERP with no hosted demo may do better to skip it. That is your call.

### awesome-selfhosted: the entry, step by step

1. Wait until the first release is more than 4 months old and a tag exists (`v0.1.0`). Mark the date in your calendar when you tag it.
2. Read the live CONTRIBUTING and the template in `.github/ISSUE_TEMPLATE/addition.md` of the [data repository](https://github.com/awesome-selfhosted/awesome-selfhosted-data).
3. Write `software/atlas.yml` **by hand** (their rule: "Machine/LLM-generated contributions are not allowed and will result in a ban"). Keep the description short and without words like "open-source" or "self-hosted". Licence: `Apache-2.0`. Pick the category that fits after reading the list (likely Money, Budgeting & Management or Inventory Management: check, do not guess).
4. Open a pull request to the data repository, not to the list's README.

### awesome-rust: the entry

Not before the project meets the popularity bar with real numbers (50 stars or 2000 crates.io downloads, or another metric you explain in the pull request). Atlas is not published on crates.io (`publish = false`), so stars are the only measure, and they cannot be asked for. Wait, and do not count on it. Format, alphabetical within the section:
`[Vigneshmaradiya/atlas](https://github.com/Vigneshmaradiya/atlas) - DESCRIPTION`.

## Drafts (rewrite in your own words)

### Show HN

Title: `Show HN: Atlas, a self-hosted open-source ERP in Rust and Postgres (early stage)`

> I have been building Atlas, an ERP you run yourself: purchasing, stock, sales, finance, controlling and manufacturing on one record. It is a Rust (Axum, SQLx) API,
> PostgreSQL with row-level security per tenant, and a React web app. Ledgers are append-only and corrected by reversal; money is NUMERIC; every state change writes an audit entry
> in the same transaction.
>
> It is early. Procure, stock, sell and reports work end to end with tests; finance, controlling and manufacturing are first slices that no accountant has reviewed, and it makes no compliance claim for any country.
>
> Try it: `git clone ... && ./scripts/quickstart.sh` starts it with demo data on localhost (needs Docker), or open it in a Codespace. [link]
>
> I would like to hear where the design is wrong, especially the tenant isolation and the ledger rules (docs/decisions/). Happy to answer anything.

Post it yourself, early in the US morning on a weekday if you like (a convention, not a rule), and answer every comment politely, including the critical ones. Do not link the post to anyone.

### r/selfhosted (after reading the live rules)

Title: `Atlas: a self-hosted ERP (Rust, Postgres, Docker Compose), early stage, looking for feedback on the install`

> Short version of what it is, what works and what does not (three lines). Install is one script, `./scripts/quickstart.sh` for a local try-out with demo data, `scripts/install.sh` for a real install with Caddy and automatic HTTPS. Backups: `scripts/backup.sh` and `restore.sh`. Licence Apache-2.0. Not production-ready. What would you want from the install and upgrade story?

Self-hosters care about: resource use (state what you measured, nothing else), backups, upgrades, no phone-home. The README and [install guide](../operations/install.md) cover them; link, do not paste.

### r/rust (after asking the moderators if unsure)

Title: `Atlas: multi-tenant ERP in Axum + SQLx with Postgres RLS and append-only ledgers (early)`

> Focus on the Rust: the modular monolith layout (`crates/domains`, `crates/platform`), the tenant-scoped transaction helper, RLS and composite foreign keys, the hash chain over journal entries, `rust_decimal` for money. Ask a concrete question you want reviewed.

### dev.to

An article, not an announcement: for example "How Atlas enforces tenant isolation with Postgres row-level security" or "Why an ERP ledger is append-only", drawn from [ADR 0001](../decisions/0001-tenant-isolation-rls.md) and [ADR 0028](../decisions/0028-ledger-hash-chain.md), with the repository linked at the end. It must teach something on its own.

### Product Hunt (optional)

Tagline under 60 characters: "Self-hosted open-source ERP: buy, stock, sell, books". Ask for feedback in the first comment, not for upvotes. Include the honest status line.

## Timeline after the repository goes public

| When | What |
| --- | --- |
| Day 0 | Make public (owner). Check the repository as a logged-out visitor: README, images, links. Run `HOMEPAGE=<site address> scripts/github-setup.sh --apply` (description, topics), upload the social image, enable Discussions, create the starter issues. Tag `v0.1.0`. |
| Day 1 to 2 | Deploy the site (Pages workflow). Ask two people you know to try the quickstart and report what broke; fix it. |
| Week 1 | One Show HN post if the try-it path works and you can stay online for the day. Read and answer every issue and discussion. |
| Week 2 | r/selfhosted and/or r/rust, one post each, on different days. One dev.to article. |
| Month 1 | Review what people asked; update the README FAQ. Merge first outside pull requests. |
| Month 4 or later | If tagged more than 4 months ago and still maintained: the awesome-selfhosted pull request. awesome-rust only if the popularity bar is met on its own. |

If a post gets no response, that is normal. Do not repost the same thing; improve the project and try again when there is something new.

## Maintainers' response routine for the first issues and pull requests

- **Within one day** (first two weeks): reply to every new issue, discussion and pull request, even if only "thanks, I will look on Saturday". Label it (`type: bug`, `type: feature`, `good first issue`, `help wanted`).
- **A bug report**: thank them, ask for the version and steps if missing, reproduce it, then either fix it or label it `help wanted` with a pointer to the code. Security issues go to [SECURITY.md](../../SECURITY.md); move any public report there politely.
- **A feature request**: say whether it fits the [roadmap](../strategy/roadmap.md); if not, say why, kindly and once. Offer to discuss design in the issue before code.
- **A first pull request**: thank them by name; if the DCO sign-off is missing, give the one command (`git rebase --signoff main`); review for tenant isolation, money, audit and tests as [CONTRIBUTING.md](../../CONTRIBUTING.md) says; prefer asking for a small change over rewriting their work; squash-merge and credit them in the message.
- **Rude or off-topic**: apply the [Code of Conduct](../../CODE_OF_CONDUCT.md); one warning, then lock or remove.
- **Do not**: argue in public, promise dates, accept large unsolicited features without an issue, or merge something you did not understand.
