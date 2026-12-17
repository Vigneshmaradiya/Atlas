import { useReducedMotion } from 'motion/react'
import { useEffect, useState, type RefObject } from 'react'
import { ScrollProgress } from '@/components/magicui/scroll-progress'

/** A thin reading-progress line under the top bar for long pages (Help, records). It follows the shell's own scroll area, `main`. */
export function PageScrollProgress() {
  const still = useReducedMotion()
  // `main` is committed after this component renders on a first load, so look it up once mounted (useScroll throws on an empty ref).
  const [container, setContainer] = useState<RefObject<HTMLElement | null> | null>(null)
  useEffect(() => { const el = document.getElementById('main'); if (el) setContainer({ current: el }) }, [])
  return still || !container ? null : <ScrollProgress container={container} className="top-[4.5rem] h-0.5" />
}
