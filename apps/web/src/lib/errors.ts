/** Message for a failed API call: 403 gets a friendly line, otherwise the server's own message. */
export const message = (status: number, fallback?: string) =>
  status === 403 ? "You don't have permission to do this." : (fallback ?? `Request failed (HTTP ${status})`)
