/** What the API said besides the message (all optional): see `ErrorDetail` in the OpenAPI contract. */
export type ErrorExtra = { code?: string; requestId?: string; retryAfter?: number; field?: string; permission?: string }

/** "5 seconds", "2 minutes": how long to wait, in the words a person uses. */
export const waitText = (seconds: number) => (seconds < 90 ? `${seconds} second${seconds === 1 ? '' : 's'}` : `${Math.ceil(seconds / 60)} minutes`)

/** Message for a failed API call, in plain words: 403 says what is missing, 429 how long to wait, an outage nobody can fix from
 * the screen says so; otherwise the server's own message. */
export function message(status: number, fallback?: string, extra: ErrorExtra = {}): string {
  // Only when the API named the permission; any other 403 (a deactivated account, a missing header) keeps its own message.
  if (status === 403 && extra.permission) return `You don't have permission to do this (it needs "${extra.permission}"). Ask an administrator to add it to your role.`
  if (status === 403 && (!fallback || fallback === 'not permitted')) return "You don't have permission to do this. Ask an administrator."
  if (status === 429 && extra.retryAfter) return `You are doing that too often. Try again in ${waitText(extra.retryAfter)}.`
  if (status === 500) return 'Something went wrong on our side. Try again.'
  if (!fallback && [502, 503, 504].includes(status)) return 'Atlas is not available right now. Try again in a moment.'
  return fallback ?? `Request failed (HTTP ${status})`
}
