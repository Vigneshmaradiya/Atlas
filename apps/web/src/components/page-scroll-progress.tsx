import { useReducedMotion } from 'motion/react'
import { useMemo } from 'react'
import { ScrollProgress } from '@/components/magicui/scroll-progress'

/** A thin reading-progress line under the top bar for long pages (Help, records). It follows the shell's own scroll area, `main`. */
export function PageScrollProgress() {
  const still = useReducedMotion()
  const container = useMemo(() => ({ current: document.getElementById('main') }), [])
  return still ? null : <ScrollProgress container={container} className="top-[4.5rem] h-0.5" />
}
