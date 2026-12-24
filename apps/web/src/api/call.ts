import { message, type ErrorExtra } from '@/lib/errors'

/** A failed API call: carries the HTTP status so callers and retry rules can tell client errors from outages, and what the API said
 * besides the message. Status 0 means no answer at all (offline, unreachable, timed out). For a 5xx the message ends with the
 * reference (request id) a person can quote; `plain` is the message without it. */
export class ApiFailure extends Error {
  status: number
  code?: string
  requestId?: string
  retryAfter?: number
  /** A 422 about one input: its key in the request body. */
  field?: string
  permission?: string
  plain: string
  constructor(status: number, serverMessage?: string, extra: ErrorExtra = {}) {
    const plain = message(status, serverMessage, extra)
    super(status >= 500 && extra.requestId ? `${plain} (Reference: ${extra.requestId})` : plain)
    this.status = status
    this.plain = plain
    Object.assign(this, extra)
  }
}

type Result<T> = { data?: T; error?: unknown; response: Response }
type Body = { error?: { code?: string; message?: string; request_id?: string; field?: string; permission?: string } }

/** The failure for a non-2xx answer: the API's message and extras, the request id from the body or the response header. */
export function failureOf(response: Response, error: unknown): ApiFailure {
  const e = (error as Body | undefined)?.error
  const wait = Number(response.headers.get('Retry-After'))
  return new ApiFailure(response.status, e?.message, {
    code: e?.code,
    requestId: e?.request_id ?? response.headers.get('x-request-id') ?? undefined,
    retryAfter: wait > 0 ? Math.ceil(wait) : undefined,
    field: e?.field,
    permission: e?.permission,
  })
}

/** Unwraps an openapi-fetch result: the data on success, an `ApiFailure` with the server's message otherwise. */
export async function ok<T>(request: Promise<Result<T>>): Promise<T> {
  const { data, error, response } = await request
  if (!response.ok || data === undefined) throw failureOf(response, error)
  return data
}

/** Like `ok`, for calls that return nothing useful. */
export async function done(request: Promise<{ error?: unknown; response: Response }>): Promise<void> {
  const { error, response } = await request
  if (!response.ok) throw failureOf(response, error)
}

/** The message without the "(Reference: …)" tail, for screens that show the reference on its own line with a Copy button. */
export const plainMessage = (e: Error) => (e instanceof ApiFailure ? e.plain : e.message)

/** The request id worth showing for this error: a server error's (5xx), or any failure's when `always`. */
export const referenceOf = (e: unknown, always = false) => (e instanceof ApiFailure && (always || e.status >= 500) ? e.requestId : undefined)

/** Retry a failed read once, but only when the server or network failed, never for a 4xx the user must fix. */
export const retryRead = (count: number, err: Error) =>
  count < 1 && !(err instanceof ApiFailure && err.status > 0 && err.status < 500)
