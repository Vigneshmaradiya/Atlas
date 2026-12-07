import { toast } from 'sonner'

/**
 * Runs one call per selected row, one after the other, and says how it went. Each call is its own change with its own
 * audit entry, so a failure part-way leaves the earlier ones done; the message names how many failed and why the first did.
 */
export async function runBulk<T>(rows: T[], verb: string, call: (row: T) => Promise<void>): Promise<number> {
  let done = 0
  let firstError = ''
  for (const row of rows) {
    try { await call(row); done++ } catch (e) { firstError ||= (e as Error).message }
  }
  const failed = rows.length - done
  if (failed === 0) toast.success(`${done} ${verb}`)
  else toast.error(`${done} ${verb}, ${failed} failed: ${firstError}`)
  return done
}
