import type { components } from '@/api/schema'
import type { GridColumn } from '@/components/data-grid/types'
import { EmailStatus, ResendButton } from '@/components/email-document'
import { formatDateTime } from '@/lib/format'

/** Plain size for an attachment: "48 KB", "1.2 MB". */
const fileSize = (n: number) => (n < 1024 * 1024 ? `${Math.max(1, Math.round(n / 1024))} KB` : `${(n / 1024 / 1024).toFixed(1)} MB`)

export type EmailMessage = components['schemas']['EmailMessage']

export const emailColumns = (withDoc: boolean): GridColumn<EmailMessage>[] => [
  { id: 'created', header: 'When', value: (m) => m.created_at, render: (m) => formatDateTime(m.created_at) },
  ...(withDoc ? [{ id: 'doc', header: 'Document', value: (m: EmailMessage) => m.doc_number }] : []),
  { id: 'to', header: 'To', value: (m) => m.to_addresses.join(', '), render: (m) => <span className="break-all">{m.to_addresses.join(', ')}{m.cc_addresses.length > 0 && <span className="block text-xs text-muted-foreground">Cc {m.cc_addresses.join(', ')}</span>}</span> },
  { id: 'status', header: 'Status', value: (m) => m.status, render: (m) => <div><EmailStatus m={m} />{m.last_error && <p className="mt-1 max-w-xs whitespace-normal text-xs text-destructive">{m.last_error}</p>}</div> },
  { id: 'subject', header: 'Subject', value: (m) => m.subject },
  { id: 'pdf', header: 'Attachment', value: (m) => m.attachment_name ?? '', render: (m) => (m.attachment_name ? <span className="break-all">{m.attachment_name}<span className="block text-xs text-muted-foreground">{fileSize(m.attachment_size ?? 0)}</span></span> : <span className="text-muted-foreground">None</span>) },
  { id: 'who', header: 'Sent by', value: (m) => m.created_by_email ?? '' },
  { id: 'actions', header: 'Actions', value: () => '', sortable: false, render: (m) => <ResendButton m={m} /> },
]

