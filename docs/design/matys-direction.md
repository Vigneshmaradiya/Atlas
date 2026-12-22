# Design direction 2: the Matys level

Status: proposal for approval, then an ADR. Reference: https://www.matys.ai/ (viewed as screenshots on 2026-12-22; the page's CSS was not
inspected, so every value below is read from the pictures and is approximate until measured in dev tools).

## What the reference does, and what we take from it

| Matys (observed) | Atlas app screen (what we build) |
|---|---|
| Warm cream ground that fades to peach and sage, never flat white | App ground `#f6f1ea` to `#f3ece4` with a faint warm radial at the top; panels stay white |
| Headlines in a light, tightly tracked grotesque, big, two lines with the second line lighter | Page titles 32-40px, weight 400-500, tracking -0.02em; the section sentence under it in muted ink |
| Black pill buttons, white pill secondary, 40px | Keep the black active pill; secondary white with a hairline border |
| Product shown as real UI cards: dense small type, hairline borders, soft shadow, a KPI with a green delta arrow and "last period" | KPI tile: value, delta chip (arrow, sign, percent), "vs last period" caption; sparkline optional |
| A dark composer with a paperclip, source icons (Gmail, Notion, Postgres) and a send key | The "Ask Atlas" composer: dark pill-card, attachments, data-source chips (Purchasing, Finance, Stock...), enter to send |
| "Reasoning, 6 steps" disclosure under an answer | Every Ask Atlas answer shows its steps (which reports and filters were used) and can be opened |
| One orange accent in charts (bars), muted greys for the rest | One accent per chart, `#e8590c`-like warm orange, comparison in grey; no rainbow donuts |
| Dashboards built from a request, not by default | "Build a dashboard from this answer" saves it to Home |
| Announcement pill, trust row, repeated primary CTA | Not for app screens: only the public landing page |
| Animated gradient hero | Landing page only; the app stays calm |

## Tokens to add (measure against the live page before locking)

- Ground: `--bg-warm: #f6f1ea`, `--bg-warm-2: #f2e9e0`; dark mode keeps today's navy-black but warms the panel border.
- Ink: `#1b1a17`; muted `#6b665e`; hairline `#e6dfd5`.
- Accent: orange `#e8590c` (charts, focus ring uses black), success `#2f7d4f`, danger `#c2412d`.
- Type: keep Manrope for numbers and UI; headings move to a display weight (Manrope 300-500 at large sizes) until a font decision is made
  (any new font must be OFL and self-hosted).
- Radius: panels 24px, cards 16px, pills full. Shadows: `0 1px 0 #fff inset, 0 8px 30px rgba(60,40,20,.06)`.

## Screens that carry the new feel first

1. **Home** becomes a briefing: a greeting, the composer, 4 KPI tiles with deltas, "what needs your attention" (approvals, shortages,
   overdue invoices), pinned dashboards.
2. **Ask Atlas** as a full screen and a side drawer on every page.
3. **Dashboards** (own, shared, pinned) built from answers.
4. **Control tower** restyled (done as functions; now the look).
5. **Public landing page** with the animated gradient hero and real product screenshots.

## Rules

Same as ADR 0031 and the checklist in `docs/development/ui-review-checklist.md`; plus: no decoration without a job, every chart has a
text reading, one accent per view, motion only to explain a change, reduced-motion respected.
