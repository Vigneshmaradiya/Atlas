/** A line's tax choice: a code or a group id, or neither (the server then uses the product's default, or the old rate field). */
export type TaxPick = { code: string; group: string }
export const noTax: TaxPick = { code: '', group: '' }
/** The two body fields every document line takes. */
export const taxBody = (p: TaxPick) => ({ tax_code_id: p.code || null, tax_group_id: p.group || null })
export const pickOf = (l: { tax_code_id?: string | null; tax_group_id?: string | null }): TaxPick => ({ code: l.tax_code_id ?? '', group: l.tax_group_id ?? '' })
