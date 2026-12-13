import { useReducedMotion } from 'motion/react'
import type { ReactNode } from 'react'
import { BlurFade } from '@/components/magicui/blur-fade'

/** Opens a page with one short Magic UI BlurFade. Nothing at all for visitors who prefer reduced motion, so tests and screen readers see the page at once. */
export function PageEntrance({ children }: { children: ReactNode }) {
  const still = useReducedMotion()
  return still ? <>{children}</> : <BlurFade duration={0.2} offset={4} blur="3px" className="space-y-6">{children}</BlurFade>
}
