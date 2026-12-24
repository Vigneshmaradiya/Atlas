/** The control inside `root` that a 422's `field` (a key of the request body, such as `code` or `admin_name`) belongs to: one named
 * `field`, or with id `field`, or an id ending in `-field` (the forms' ids look like "s-code" and "s-admin-name"). Null when none matches,
 * so the caller falls back to showing the message on its own.
 * shortcut: the id-suffix match is a convention, not a registry; give a control a `name` when two ids could end the same way. */
export function controlFor(root: HTMLElement, field: string | undefined): HTMLInputElement | null {
  if (!field) return null
  const dashed = field.replace(/_/g, '-')
  const controls = Array.from(root.querySelectorAll<HTMLInputElement>('input, select, textarea, button[role="combobox"]'))
  const exact = controls.filter((c) => c.getAttribute('name') === field || c.id === field || c.id === dashed)
  if (exact.length) return exact.length === 1 ? exact[0] : null
  const suffix = controls.filter((c) => c.id.endsWith(`-${dashed}`))
  return suffix.length === 1 ? suffix[0] : null // two candidates: guess nothing, the message shows on its own
}
