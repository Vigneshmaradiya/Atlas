/**
 * One help topic: the words behind a page's guide panel and its entry on /help. Plain data with no imports, so it can be
 * translated, searched, and reused by docs. Keep it TRUE to how the page behaves; say so when a thing is not built.
 */
export type HelpTopic = {
  id: string
  title: string
  /** The page it explains. */
  path: string
  /** What the page is for: one or two short sentences. */
  purpose: string
  /** How it works: 3 to 5 short points. */
  how: string[]
  /** Set it up: numbered steps. */
  steps: string[]
  /** One worked example with real-looking values. */
  example: { title: string; text: string }
  /** Said plainly when part of the feature does not exist yet. */
  notBuilt?: string
  /** Extra words /help search should match. */
  keywords?: string
}
