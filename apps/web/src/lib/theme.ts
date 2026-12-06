import { useSyncExternalStore } from 'react'

export type Theme = 'light' | 'dark' | 'system'
const KEY = 'atlas-theme'
const listeners = new Set<() => void>()
const media = typeof window === 'undefined' ? null : window.matchMedia('(prefers-color-scheme: dark)')

export const stored = (): Theme => {
  const v = localStorage.getItem(KEY)
  return v === 'light' || v === 'dark' ? v : 'system'
}
/** Whether dark colours apply for a choice. */
export const isDark = (t: Theme) => t === 'dark' || (t === 'system' && !!media?.matches)

function apply() {
  document.documentElement.dataset.theme = isDark(stored()) ? 'dark' : 'light'
  listeners.forEach((l) => l())
}
media?.addEventListener('change', apply) // "system" follows the OS live

export function setTheme(t: Theme) {
  if (t === 'system') localStorage.removeItem(KEY)
  else localStorage.setItem(KEY, t)
  apply()
}

const subscribe = (cb: () => void) => {
  listeners.add(cb)
  return () => listeners.delete(cb)
}

/** The user's choice (light, dark or follow the system) and whether dark is in effect. */
export function useTheme() {
  const theme = useSyncExternalStore(subscribe, stored, () => 'system' as Theme)
  return { theme, dark: isDark(theme), setTheme }
}
