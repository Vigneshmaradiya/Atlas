import { useMemo } from 'react'
import { accessFor, sectionsOf, spaceById } from '@/shell/spaces'

/**
 * What someone with these permissions sees: their spaces and the apps in each, and (for a person, not a role) every app they
 * do not get with the reason: the permission code they lack, or the organisation's switched-off module. Read-only.
 */
export function AccessSummary({ permissions, modules, showWhy = false }: { permissions: string[]; modules: string[]; showWhy?: boolean }) {
  const access = useMemo(() => {
    const held = new Set(permissions)
    const on = new Set(modules)
    return accessFor((p) => held.has(p), (m) => on.has(m))
  }, [permissions, modules])
  return (
    <div className="space-y-4 text-sm">
      <section aria-label="Spaces" className="space-y-2">
        <h3 className="font-medium">Spaces</h3>
        {access.spaces.length === 0 ? <p className="text-muted-foreground">No spaces: nothing is allowed yet.</p> : (
          <ul className="grid gap-2 sm:grid-cols-2">
            {access.spaces.map((id) => (
              <li key={id} className="rounded-dense border p-3">
                <div className="font-medium">{spaceById(id)?.label}</div>
                <div className="mt-1 text-xs text-muted-foreground">{sectionsOf(id, access.apps).flatMap((g) => g.items).map((i) => i.label).join(', ')}</div>
              </li>
            ))}
          </ul>
        )}
      </section>
      {showWhy && (
        <section aria-label="Apps not available" className="space-y-2">
          <h3 className="font-medium">Not available, and why</h3>
          {access.hidden.length === 0 ? <p className="text-muted-foreground">Every app is available.</p> : (
            <ul className="divide-y rounded-card border">
              {access.hidden.map(({ app, why, code }) => (
                <li key={app.item.to} className="flex items-center justify-between gap-3 px-3 py-1.5">
                  <span>{app.item.label}</span>
                  <span className="text-xs text-muted-foreground">{why === 'module' ? `The ${app.group} module is switched off` : <>Needs permission <code>{code}</code></>}</span>
                </li>
              ))}
            </ul>
          )}
        </section>
      )}
    </div>
  )
}
