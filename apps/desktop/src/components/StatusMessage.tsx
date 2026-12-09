import { AlertCircle, AlertTriangle, CheckCircle2, CircleHelp, Clock, Inbox, LoaderCircle, Send, ShieldOff, XCircle } from 'lucide-react'
import type { ReactNode } from 'react'
import type { ChangeOutcome } from '../types/opendefaults'

type Status = ChangeOutcome | 'loading' | 'empty' | 'error'
const statuses = {
  Requested: { icon: Send, label: 'Change requested', detail: 'Verify to check the current default.', tone: 'neutral' },
  PendingUser: { icon: Clock, label: 'Pending user action', detail: 'Finish the change in the operating system, then verify the default here.', tone: 'warning' },
  Verified: { icon: CheckCircle2, label: 'Verified', detail: 'The operating system reports the requested default.', tone: 'success' },
  Failed: { icon: XCircle, label: 'Change failed', detail: 'The operating system could not complete the request.', tone: 'error' },
  Unsupported: { icon: ShieldOff, label: 'Unsupported', detail: 'The operating system does not support this action.', tone: 'warning' },
  Conflict: { icon: AlertTriangle, label: 'Conflict', detail: 'The observed default differs from the expected application. Review a fresh plan before trying again.', tone: 'warning' },
  Unknown: { icon: CircleHelp, label: 'Unknown result', detail: 'The operating system could not confirm the requested default.', tone: 'warning' },
  loading: { icon: LoaderCircle, label: 'Loading…', detail: '', tone: 'neutral' },
  empty: { icon: Inbox, label: 'No results', detail: '', tone: 'neutral' },
  error: { icon: AlertCircle, label: 'Unable to load', detail: '', tone: 'error' },
} as const

export function StatusMessage({ status, title, detail, children }: {
  status: Status
  title?: string
  detail?: string | null
  children?: ReactNode
}) {
  const { icon: Icon, tone, label, detail: defaultDetail } = statuses[status]
  const description = detail || defaultDetail
  return <div className="status-message" data-tone={tone}>
    <div className="status-copy" role={tone === 'error' ? 'alert' : 'status'}>
      <Icon size={16} className={status === 'loading' ? 'loading-icon' : undefined} aria-hidden="true" />
      <div>
        <strong>{title ?? label}</strong>
        {description && <div className="muted">{description}</div>}
      </div>
    </div>
    {children}
  </div>
}
