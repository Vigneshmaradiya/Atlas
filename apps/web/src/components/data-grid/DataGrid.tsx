import { columnVisibilityFeature, createColumnHelper, rowSortingFeature, tableFeatures, useTable, type SortingState, type ColumnVisibilityState } from '@tanstack/react-table'
import { ArrowDown, ArrowUp, Bookmark, ChevronsUpDown, Columns3, Download, Rows2, Rows3 } from 'lucide-react'
import { useEffect, useMemo, useState, type ReactNode } from 'react'
import { EmptyState, ErrorState, TableSkeleton } from '@/components/page'
import { OptionSelect } from '@/components/controls'
import { Field, FormDialog } from '@/components/form'
import { Input } from '@/components/ui/input'
import { useSavedViews } from './useSavedViews'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { DropdownMenu, DropdownMenuCheckboxItem, DropdownMenuContent, DropdownMenuGroup, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { toast } from 'sonner'
import { download, toCsv } from '@/lib/csv'
import { formatAmount, formatDate, formatDateTime, formatMoney, formatQty } from '@/lib/format'
import { cn } from '@/lib/utils'
import type { GridColumn, PageState, SortState } from './types'

const features = tableFeatures({ rowSortingFeature, columnVisibilityFeature })
const PAGE_SIZES = [10, 25, 50, 100]
const right = new Set(['number', 'amount', 'money'])

/** A missing value is a quiet dash for the eye and the word "none" for a screen reader. */
const Missing = () => <span className="text-muted-foreground"><span aria-hidden className="inline-block h-px w-3 bg-current align-middle opacity-60" /><span className="sr-only">none</span></span>

function cellText<T>(col: GridColumn<T>, row: T): ReactNode {
  const v = col.value(row)
  if (v === null || v === undefined || v === '') return <Missing />
  switch (col.kind) {
    case 'number': return formatQty(String(v))
    case 'amount': return formatAmount(String(v))
    case 'money': return formatMoney(String(v), col.currency?.(row))
    case 'date': return formatDate(String(v))
    case 'datetime': return formatDateTime(String(v))
    default: return String(v)
  }
}

/** Sorts rows in the browser, for lists the API returns whole. Compares numbers as numbers, text with locale rules. */
function sortRows<T>(rows: T[], col: GridColumn<T> | undefined, desc: boolean): T[] {
  if (!col) return rows
  const num = col.kind === 'number' || col.kind === 'amount' || col.kind === 'money'
  const key = (r: T) => { const v = col.value(r); return v === null || v === undefined ? '' : String(v) }
  const out = [...rows].sort((a, b) => num ? Number(key(a)) - Number(key(b)) : key(a).localeCompare(key(b), undefined, { numeric: true, sensitivity: 'base' }))
  return desc ? out.reverse() : out
}

type Props<T> = {
  /** Names the table for screen readers. */
  caption: string
  columns: GridColumn<T>[]
  rows: T[] | undefined
  getRowId: (row: T) => string
  loading?: boolean
  error?: Error | null
  onRetry?: () => void
  /** Sorting. `onSortChange` makes it the caller's job (server-side); otherwise the grid sorts the rows it has. */
  sort?: SortState
  onSortChange?: (sort: SortState) => void
  /** Paging, driven by the server's limit/offset/total. */
  page?: PageState
  onPageChange?: (offset: number) => void
  onLimitChange?: (limit: number) => void
  /** Filters above the table: the filter bar. */
  /** Status tabs with counts, shown first in the panel. */
  tabs?: ReactNode
  toolbar?: ReactNode
  /** The visible table title; the row count follows it. */
  title?: string
  /** Buttons at the right of the table title, before Columns. */
  actions?: ReactNode
  empty?: ReactNode
  /** The column chooser. On by default; turn off for small tables embedded in a record page. */
  columnPicker?: boolean
  /** Adds an Export button. Returns every row matching the current search and filters (not just this page); the file holds the visible columns. */
  exportAll?: () => Promise<{ rows: T[]; truncated?: boolean }>
  /** Adds a checkbox to each row. The grid keeps the selection (cleared when the rows change) and shows what this returns above the table. */
  bulk?: (selected: T[], clear: () => void) => ReactNode
  /** Under 640px show each row as a compact card (first column as the title, the rest as label and value) instead of a sideways-scrolling table. */
  cards?: boolean
}

/**
 * The one table for lists. Columns are data (`GridColumn`), so every list gets sorting, a column picker, paging, loading,
 * empty and error states the same way. Built on TanStack Table; React owns the markup and accessibility.
 */
export function DataGrid<T>({ caption, columns, rows, getRowId, loading, error, onRetry, sort, onSortChange, page, onPageChange, onLimitChange, tabs, toolbar, title, actions, empty, columnPicker = true, exportAll, bulk, cards }: Props<T>) {
  // Row density is a per-person habit, shared by every list and remembered between visits.
  const [dense, setDense] = useState(() => { try { return localStorage.getItem('atlas-density') === 'compact' } catch { return false } })
  const toggleDense = () => setDense((d) => { try { localStorage.setItem('atlas-density', d ? 'comfortable' : 'compact') } catch { /* private mode: keep it for this visit */ } return !d })
  const [localSort, setLocalSort] = useState<SortState>(null)
  const serverSide = !!onSortChange
  const active = serverSide ? (sort ?? null) : localSort
  const [visibility, setVisibility] = useState<ColumnVisibilityState>(() => Object.fromEntries(columns.filter((c) => c.defaultHidden).map((c) => [c.id, false])))

  const data = useMemo(() => {
    if (!rows) return []
    return serverSide ? rows : sortRows(rows, columns.find((c) => c.id === active?.id), !!active?.desc)
  }, [rows, serverSide, columns, active])

  const defs = useMemo(() => {
    const helper = createColumnHelper<typeof features, T>()
    return columns.map((c) => helper.accessor((row) => c.value(row), { id: c.id, header: c.header, enableSorting: !!c.sortable, meta: c }))
  }, [columns])

  const sorting: SortingState = active ? [{ id: active.id, desc: active.desc }] : []
  const table = useTable({
    features,
    columns: defs,
    data,
    getRowId,
    manualSorting: true, // sorting is applied above (server or `sortRows`), the table only holds the state
    state: { sorting, columnVisibility: visibility },
    onColumnVisibilityChange: setVisibility,
  })

  // Saved views (ADR 0026): named column choices kept on the server per person, so they follow them between browsers.
  const gridKey = caption.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 60) || 'grid'
  const saved = useSavedViews(gridKey)
  const [naming, setNaming] = useState(false)
  const [viewName, setViewName] = useState('')
  const hiddenNow = () => columns.filter((c) => visibility[c.id] === false).map((c) => c.id)
  const applyView = (hidden: string[]) => setVisibility(Object.fromEntries(columns.map((c) => [c.id, !hidden.includes(c.id)])))

  const byId = new Map(columns.map((c) => [c.id, c]))

  // Keyboard for list pages (not for small tables inside a record): `/` jumps to the search box, `j` and `k` move a row
  // highlight, Enter opens the highlighted row's link. Ignored while typing, in a dialog or in a menu.
  const keyboard = columnPicker !== false
  const rowCount = table.getRowModel().rows.length
  const [cursor, setCursor] = useState(-1)
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set())
  const [seenData, setSeenData] = useState(data)
  if (data !== seenData) { setSeenData(data); setCursor(-1); setPicked(new Set()) } // a new page, sort or search starts without a highlight or a selection
  const [exporting, setExporting] = useState(false)
  const exportCsv = async () => {
    if (!exportAll) return
    setExporting(true)
    try {
      const { rows: all, truncated } = await exportAll()
      const cols = columns.filter((c) => visibility[c.id] !== false && c.id !== 'actions')
      download(`${caption.toLowerCase().replace(/[^a-z0-9]+/g, '-')}.csv`, toCsv(cols.map((c) => c.header), all.map((r) => cols.map((c) => c.value(r)))))
      toast.success(`Exported ${all.length} rows${truncated ? ' (the first ones; narrow the filters for the rest)' : ''}`)
    } catch (e) { toast.error((e as Error).message) } finally { setExporting(false) }
  }
  useEffect(() => {
    if (!keyboard) return
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey || (e.target as HTMLElement).closest('input, textarea, select, [contenteditable], [role=dialog], [role=alertdialog], [role=menu], [role=combobox]')) return
      if (e.key === '/') {
        const search = document.querySelector<HTMLInputElement>('main input[aria-label^="Search"]')
        if (search) { e.preventDefault(); search.focus() }
      } else if (e.key === 'j' || e.key === 'k') {
        e.preventDefault()
        setCursor((c) => Math.max(0, Math.min(rowCount - 1, c + (e.key === 'j' ? 1 : -1))))
      } else if (e.key === 'Enter' && (e.target as HTMLElement).closest('button, a') === null) { // a focused link or button handles Enter itself
        document.querySelector<HTMLAnchorElement>('tr[data-cursor="true"] a')?.click()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [keyboard, rowCount])
  useEffect(() => { document.querySelector('tr[data-cursor="true"]')?.scrollIntoView({ block: 'nearest' }) }, [cursor])
  const toggleSort = (id: string) => {
    const next: SortState = active?.id !== id ? { id, desc: false } : active.desc ? null : { id, desc: true }
    if (serverSide) onSortChange?.(next); else setLocalSort(next)
  }
  const visible = columns.filter((c) => visibility[c.id] !== false)
  const first = page && page.total > 0 ? page.offset + 1 : 0
  const last = page ? Math.min(page.offset + page.limit, page.total) : 0

  const count = page?.total ?? rows?.length
  const bare = 'mx-(--panel-pad) mb-(--panel-pad)'
  return (
    <div data-grid className="overflow-hidden rounded-card bg-card shadow-soft ring-1 ring-border/70">
      {tabs}
      {toolbar && <div className="flex flex-wrap items-center gap-3 px-(--panel-pad) pt-(--panel-pad)">{toolbar}</div>}
      {<div className="flex min-h-16 flex-wrap items-center justify-between gap-3 px-(--panel-pad) py-3">
        <p data-grid-title className="flex items-center gap-2.5 text-base font-semibold tracking-tight">{title ?? caption}{count !== undefined && <span className="inline-flex h-6 items-center rounded-pill bg-muted px-2.5 text-xs font-semibold text-muted-foreground tabular-nums">{count.toLocaleString("en-IN")}</span>}</p>
        <div data-grid-actions className="flex flex-wrap items-center gap-2">
          {actions}
          {exportAll && <Button variant="secondary" size="sm" disabled={exporting || loading || !rows?.length} onClick={() => void exportCsv()}><Download className="size-4" aria-hidden />{exporting ? 'Exporting' : 'Export'}</Button>}
           <Button variant="secondary" size="icon-sm" aria-pressed={dense} aria-label="Compact rows" title={dense ? 'Switch to comfortable rows' : 'Switch to compact rows'} onClick={toggleDense}>
             {dense ? <Rows3 className="size-4" aria-hidden /> : <Rows2 className="size-4" aria-hidden />}
           </Button>
          {columnPicker && <DropdownMenu>
            <DropdownMenuTrigger render={<Button variant="secondary" size="sm" />}><Bookmark className="size-4" aria-hidden />Views</DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              {saved.views.length > 0 && <DropdownMenuGroup>
                <DropdownMenuLabel>Saved views</DropdownMenuLabel>
                {saved.views.map((v) => <DropdownMenuItem key={v.id} onClick={() => applyView(v.state.hidden)}>{v.name}</DropdownMenuItem>)}
              </DropdownMenuGroup>}
              {saved.views.length > 0 && <DropdownMenuSeparator />}
              <DropdownMenuItem onClick={() => { setViewName(''); setNaming(true) }}>Save current view</DropdownMenuItem>
              {saved.views.map((v) => <DropdownMenuItem key={v.id} variant="destructive" onClick={() => saved.remove.mutate(v, { onError: (e) => toast.error((e as Error).message) })}>Delete {v.name}</DropdownMenuItem>)}
            </DropdownMenuContent>
          </DropdownMenu>}
          {columnPicker && <DropdownMenu>
            <DropdownMenuTrigger render={<Button variant="secondary" size="sm" />}><Columns3 className="size-4" aria-hidden />Columns</DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              {columns.map((c) => (
                <DropdownMenuCheckboxItem key={c.id} checked={visibility[c.id] !== false} onCheckedChange={(v) => setVisibility((s) => ({ ...s, [c.id]: v }))} closeOnClick={false}>{c.header}</DropdownMenuCheckboxItem>
              ))}
            </DropdownMenuContent>
          </DropdownMenu>}
        </div>
      </div>}

      <FormDialog title="Save current view" description="Remembers which columns are shown. Using an existing name replaces that view." open={naming} onOpenChange={setNaming} submitLabel="Save"
        pending={saved.save.isPending} error={saved.save.error} onSubmit={() => saved.save.mutate({ name: viewName.trim(), state: { hidden: hiddenNow() } }, { onSuccess: () => { setNaming(false); toast.success('View saved') } })}>
        <Field label="View name" htmlFor="view-name"><Input id="view-name" required maxLength={60} value={viewName} onChange={(e) => setViewName(e.target.value)} /></Field>
      </FormDialog>

      {bulk && picked.size > 0 && (
        <div role="region" aria-label="Selected rows" className="mx-(--panel-pad) mb-2 flex flex-wrap items-center gap-3 rounded-pill bg-muted px-4 py-1.5 text-sm">
          <span className="font-medium tabular-nums">{picked.size} selected</span>
          {bulk(data.filter((r) => picked.has(getRowId(r))), () => setPicked(new Set()))}
          <Button variant="ghost" size="sm" onClick={() => setPicked(new Set())}>Clear</Button>
        </div>
      )}
      {error ? <ErrorState error={error} onRetry={onRetry} className={bare} /> : loading && !rows ? <div className="px-[calc(var(--panel-pad)-1rem)] pb-3"><TableSkeleton cols={Math.max(visible.length, 3)} dense={dense} /></div> : rows && rows.length === 0 ? (
        <div className={bare}>{empty ?? <EmptyState title="Nothing to show" />}</div>
      ) : (
        <>
        {cards && (
          <ul aria-label={caption} className={cn('space-y-3 px-(--panel-pad) pb-4 sm:hidden', loading && 'opacity-60')}>
            {table.getRowModel().rows.map((row) => {
              const cols = row.getAllCells().filter((c) => visibility[c.column.id] !== false).map((c) => byId.get(c.column.id)!)
              const [head, ...rest] = cols
              const fields = rest.filter((c) => c.header).slice(0, 6)
              const actions = rest.filter((c) => !c.header)
              return (
                <li key={row.id} className="space-y-2 rounded-card bg-muted/40 p-4 ring-1 ring-border/60">
                  <div className="flex items-start gap-3">
                    {bulk && <Checkbox aria-label={`Select ${columns[0]?.value(row.original) ?? 'row'}`} checked={picked.has(row.id)} className="mt-0.5"
                      onCheckedChange={(c) => setPicked((s) => { const n = new Set(s); if (c) n.add(row.id); else n.delete(row.id); return n })} />}
                    <div className="min-w-0 font-medium break-words">{head && (head.render ? head.render(row.original) : cellText(head, row.original))}</div>
                  </div>
                  <dl className="grid grid-cols-2 gap-x-4 gap-y-2 text-sm">
                    {fields.map((c) => (
                      <div key={c.id} className="min-w-0"><dt className="text-xs text-muted-foreground">{c.header}</dt><dd className="break-words tabular-nums">{c.render ? c.render(row.original) : cellText(c, row.original)}</dd></div>
                    ))}
                  </dl>
                  {actions.length > 0 && <div className="flex flex-wrap gap-2">{actions.map((c) => <span key={c.id}>{c.render ? c.render(row.original) : null}</span>)}</div>}
                </li>
              )
            })}
          </ul>
        )}
        <div className={cn('max-h-[70vh] overflow-auto px-[calc(var(--panel-pad)-1rem)] pb-3 transition-opacity', loading && 'opacity-60', cards && 'max-sm:hidden')} aria-busy={loading}>
          <Table>
            <caption className="sr-only">{caption}</caption>
            <TableHeader className="sticky top-0 z-10 bg-card">
              {table.getHeaderGroups().map((g) => (
                <TableRow key={g.id} className="hover:bg-transparent">
                  {bulk && <TableHead className="w-10 px-3"><Checkbox aria-label="Select all rows on this page" checked={data.length > 0 && picked.size === data.length} indeterminate={picked.size > 0 && picked.size < data.length}
                    onCheckedChange={(c) => setPicked(c ? new Set(data.map(getRowId)) : new Set())} /></TableHead>}
                  {g.headers.map((h) => {
                    const col = byId.get(h.column.id)!
                    const isSorted = active?.id === col.id
                    return (
                      <TableHead key={h.id} aria-sort={isSorted ? (active!.desc ? 'descending' : 'ascending') : col.sortable ? 'none' : undefined}
                        className={cn('first:sticky first:left-0 first:z-20 first:bg-grid-head', right.has(col.kind ?? '') && 'text-right')}>
                        {col.sortable ? (
                          <button type="button" onClick={() => toggleSort(col.id)} className="group/sort inline-flex items-center gap-1 rounded-sm transition-colors hover:text-foreground">
                            {col.header}
                            {isSorted ? (active!.desc ? <ArrowDown className="size-3.5" aria-hidden /> : <ArrowUp className="size-3.5" aria-hidden />) : <ChevronsUpDown className="size-3.5 opacity-0 transition-opacity group-hover/sort:opacity-60 group-focus-visible/sort:opacity-60" aria-hidden />}
                          </button>
                        ) : col.header}
                      </TableHead>
                    )
                  })}
                </TableRow>
              ))}
            </TableHeader>
            <TableBody>
              {table.getRowModel().rows.map((row, i) => (
                <TableRow key={row.id} data-cursor={keyboard && i === cursor} className={cn('group/row hover:bg-muted data-[cursor=true]:bg-muted data-[cursor=true]:[&>td:first-child]:shadow-[inset_3px_0_0_var(--primary)]', dense ? 'h-9' : 'h-14')}>
                  {bulk && <TableCell className="w-10 px-3"><Checkbox aria-label={`Select ${columns[0]?.value(row.original) ?? `row ${i + 1}`}`} checked={picked.has(row.id)}
                    onCheckedChange={(c) => setPicked((s) => { const n = new Set(s); if (c) n.add(row.id); else n.delete(row.id); return n })} /></TableCell>}
                  {row.getAllCells().filter((c) => visibility[c.column.id] !== false).map((cell) => {
                    const col = byId.get(cell.column.id)!
                    return (
                      <TableCell key={cell.id} className={cn('first:sticky first:left-0 first:z-[1] first:bg-card group-hover/row:first:bg-muted group-data-[cursor=true]/row:first:bg-muted', dense && 'py-0', right.has(col.kind ?? '') && 'text-right tabular-nums', col.kind === 'mono' && 'tabular-nums', col.kind === 'date' && 'whitespace-nowrap tabular-nums')}>
                        {col.render ? col.render(row.original) : cellText(col, row.original)}
                      </TableCell>
                    )
                  })}
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </div>
        </>
      )}

      {page && page.total > 0 && !error && (
        <div className="flex flex-wrap items-center justify-between gap-3 px-(--panel-pad) pt-1 pb-4 text-sm text-muted-foreground">
          <span aria-live="polite">{first} to {last} of {page.total}</span>
          <div className="flex items-center gap-3">
            {onLimitChange && (
              <div className="flex items-center gap-2"><span>Rows</span>
                <OptionSelect label="Rows per page" value={String(page.limit)} onChange={(v) => onLimitChange(Number(v))} options={PAGE_SIZES.map((n) => ({ value: String(n), label: String(n) }))} className="min-w-20" size="sm" />
              </div>
            )}
            <Button variant="outline" size="sm" disabled={page.offset === 0} onClick={() => onPageChange?.(Math.max(0, page.offset - page.limit))}>Previous</Button>
            <Button variant="outline" size="sm" disabled={page.offset + page.limit >= page.total} onClick={() => onPageChange?.(page.offset + page.limit)}>Next</Button>
          </div>
        </div>
      )}
    </div>
  )
}
