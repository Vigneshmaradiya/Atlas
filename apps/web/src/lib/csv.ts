/**
 * One CSV cell. Quotes are doubled and a cell with a comma, quote or line break is wrapped. A text cell that starts with
 * `=`, `+`, `@` or a tab/CR would be run as a formula by a spreadsheet, so it gets a leading apostrophe (a plain negative
 * number such as `-5.2` is left alone).
 */
export function csvCell(v: string | number | null | undefined): string {
  let s = v === null || v === undefined ? '' : String(v)
  if (/^[=+@\t\r]/.test(s) || (/^-/.test(s) && !/^-\d+(\.\d+)?$/.test(s))) s = `'${s}`
  return /[",\r\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s
}

export const toCsv = (header: string[], rows: (string | number | null | undefined)[][]) =>
  [header, ...rows].map((r) => r.map(csvCell).join(',')).join('\r\n') + '\r\n'

/** Saves text as a file in the browser. The byte-order mark makes Excel read it as UTF-8. */
export function download(name: string, text: string) {
  const url = URL.createObjectURL(new Blob(['﻿', text], { type: 'text/csv;charset=utf-8' }))
  const a = Object.assign(document.createElement('a'), { href: url, download: name })
  document.body.append(a)
  a.click()
  a.remove()
  URL.revokeObjectURL(url)
}
