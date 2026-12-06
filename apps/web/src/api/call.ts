import { message } from '@/lib/errors'

/** A failed API call: carries the HTTP status so callers and retry rules can tell client errors from outages. */
export class ApiFailure extends Error {
  status: number
  constructor(status: number, serverMessage?: string) {
    super(message(status, serverMessage))
    this.status = status
  }
}

type Result<T> = { data?: T; error?: unknown; response: Response }
const serverMessage = (e: unknown) => (e as { error?: { message?: string } } | undefined)?.error?.message

/** Unwraps an openapi-fetch result: the data on success, an `ApiFailure` with the server's message otherwise. */
export async function ok<T>(request: Promise<Result<T>>): Promise<T> {
  const { data, error, response } = await request
  if (!response.ok || data === undefined) throw new ApiFailure(response.status, serverMessage(error))
  return data
}

/** Like `ok`, for calls that return nothing useful. */
export async function done(request: Promise<{ error?: unknown; response: Response }>): Promise<void> {
  const { error, response } = await request
  if (!response.ok) throw new ApiFailure(response.status, serverMessage(error))
}

/** Retry a failed read once, but only when the server or network failed, never for a 4xx the user must fix. */
export const retryRead = (count: number, err: Error) =>
  count < 1 && !(err instanceof ApiFailure && err.status < 500)
