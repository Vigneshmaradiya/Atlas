import { PageHeader } from '@/components/page'
import { AskPanel } from '../AskPanel'

export default function Ask() {
  return (
    <div className="space-y-6">
      <PageHeader title="Ask Atlas" description="Ask about your purchasing, sales, stock and finance. Answers come from your own reports, with the steps shown, and respect what you are allowed to see." />
      <AskPanel variant="page" />
    </div>
  )
}
