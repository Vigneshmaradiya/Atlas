# 0013: Web UI architecture and design system

Status: accepted (design reviewed with the advisor)

## Decisions

- **Stack: React 19 + Next.js + TypeScript** (ADR 0005, moved from Vite by ADR 0018). Rust owns the backend and authentication; the UI is a static
  bundle, easy to self-host. A separate server-rendered app is only worth adding for a public site or customer portal.
- **Components:** shadcn/ui `base-nova` on Base UI primitives (accessible behaviour: focus, keyboard, ARIA), owned in
  `src/components/ui`. Product-level pieces (`PageHeader`, `Section`, `EmptyState`, `ErrorState`, `StatusBadge`, shell)
  live beside them. Libraries for harder problems are adopted deliberately, each for a stated reason:
  TanStack Table (data grids: sort, filter, column control, paging), React Hook Form + Zod (forms and validation, with server
  field errors), Recharts (charts), cmdk (command palette), react-day-picker (dates), Sonner (accessible toasts).
- **Design direction:** deep-ink sidebar and structure, warm off-white canvas, one brass accent; an elegant serif
  (Instrument Serif, OFL) for page titles and key figures only, Geist for everything read or operated, tabular figures in numbers.
  Status colours (success, warning, info, destructive) are separate from the accent and always come with a label.
- **Theming:** tokens in `src/index.css` (OKLCH). Light, dark and "system"; the choice persists and is applied by an inline
  script before first paint (no flash). Pages use tokens, never hard-coded colours.
- **Shell and workflow patterns** (SAP Fiori-style): launchpad Home with live counts; grouped sidebar; shell bar with global search
  (Ctrl/Cmd+K), theme and account menus; breadcrumbs; list report (filters, table, paging); object page (key facts, status,
  linked documents); confirm dialogs for consequential actions; toasts for outcomes.
- **Permissions in the UI are convenience only.** `/me` returns the permission list and tenant name; the menu and actions hide what the
  user cannot use. The API checks every action, so a hidden control is never a security boundary.
- **Data access:** one helper (`ok`/`done`) turns an API call into data or an `ApiFailure` with status. Reads retry once on
  server or network errors, never on 4xx; mutations never retry. Money and quantities stay as the API's decimal strings and are
  only formatted for display (`formatMoney`, `en-IN`), never added up in the browser.
- **Accessibility target: WCAG 2.2 AA.** Skip link, labelled landmarks, focus moved to content on navigation, visible focus,
  reduced-motion respected. An axe check runs in CI on every main screen in both themes and fails on serious or critical issues.
  It does not replace keyboard and screen-reader testing.

## Not built yet

Per-screen rework onto grids and forms, charts, field-level server errors, company switcher (needs API filters), notifications,
saved list views, export, audit/change-history view on documents (needs a read API), full responsive pass on phones, i18n.
