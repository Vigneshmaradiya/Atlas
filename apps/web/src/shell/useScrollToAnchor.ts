import { useEffect } from 'react'
import { useLocation } from 'react-router'

/** The part of a page to highlight for an anchor: a field's wrapper or a switch's label, else the section, else the element. */
function highlightTarget(el: HTMLElement): HTMLElement {
  if (el.matches('input, select, textarea, button')) return el.closest('label') ?? el.parentElement ?? el
  return el.closest('section') ?? el
}

/**
 * Opening a search result for a setting navigates to `/page#anchor`. Once that page (lazy-loaded, often still fetching) has the
 * element, scroll it to the middle and highlight it for a moment. Gives up after about four seconds: the page is then simply open.
 */
export function useScrollToAnchor() {
  const { pathname, hash, key } = useLocation()
  useEffect(() => {
    let id = ''
    try { id = decodeURIComponent(hash.slice(1)) } catch { return }
    if (!id || id === 'main') return // `#main` is the skip link
    let tries = 0
    let timer: ReturnType<typeof setTimeout>
    let target: HTMLElement | undefined
    const find = () => {
      const el = document.getElementById(id)
      if (!el) { if (++tries < 40) timer = setTimeout(find, 100); return }
      const calm = window.matchMedia('(prefers-reduced-motion: reduce)').matches
      el.scrollIntoView({ block: 'center', behavior: calm ? 'auto' : 'smooth' })
      target = highlightTarget(el)
      target.classList.add('search-highlight')
      timer = setTimeout(() => target?.classList.remove('search-highlight'), 2600)
    }
    timer = setTimeout(find, 60) // after the shell has moved focus and scroll to the top of the new page
    return () => { clearTimeout(timer); target?.classList.remove('search-highlight') }
  }, [pathname, hash, key])
}
