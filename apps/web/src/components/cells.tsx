import { Avatar } from '@/components/pills'
import { cn } from '@/lib/utils'

/** The small rounded chip that carries a code, SKU or document number. */
export function CodeChip({ children, className }: { children: React.ReactNode; className?: string }) {
  return <span className={cn('inline-block shrink-0 rounded-pill bg-muted px-2 py-0.5 align-middle text-[0.6875rem] leading-4 font-medium text-muted-foreground tabular-nums', className)}>{children}</span>
}

/** A name with its code beside it as a small chip: one look for every product, supplier, customer, warehouse and account in a table or header.
 * The name truncates (full text on hover) and the chip never wraps, so it holds in compact rows and in both themes. Print sheets stay plain text. */
export function EntityCell({ name, code, codeFirst, avatar, className }: { name: string; code?: string | null; codeFirst?: boolean; avatar?: boolean; className?: string }) {
  const chip = code ? <CodeChip>{code}</CodeChip> : null
  return (
    <span className={cn('inline-flex max-w-full min-w-0 items-center gap-2 align-middle', className)}>
      {avatar && <Avatar name={name} size="sm" />}
      {codeFirst && chip}
      <span className="min-w-0 truncate font-medium" title={name}>{name}</span>
      {!codeFirst && chip}
    </span>
  )
}

/** The product (or item) name with its SKU chip. */
export function ProductCell({ name, sku, ...rest }: { name: string; sku?: string | null; avatar?: boolean; className?: string }) {
  return <EntityCell name={name} code={sku} {...rest} />
}
