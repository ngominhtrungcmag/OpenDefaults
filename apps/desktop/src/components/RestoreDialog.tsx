import * as Dialog from '@radix-ui/react-dialog'
import { useEffect, useRef, useState } from 'react'
import { commandError, tauri } from '../lib/tauri'
import { associationLabel } from '../lib/presentation'
import { useAppStore } from '../store/useAppStore'
import type { ChangeOutcome, CommandError, PreparedRestore, RestoreItem, RestorePlan, RestoreStatus } from '../types/opendefaults'
import { StatusMessage } from './StatusMessage'
import { Button } from './ui/button'
import { DialogContent } from './ui/dialog'

const statusLabels: Record<RestoreStatus, string> = {
  Ready: 'Ready', AlreadySet: 'Already set', MissingApp: 'App missing', Conflict: 'Conflict', Error: 'Error',
}
const outcomeLabels: Record<ChangeOutcome, string> = {
  Requested: 'Requested', PendingUser: 'Pending user action', Verified: 'Verified', Failed: 'Failed',
  Unsupported: 'Unsupported', Conflict: 'Conflict', Unknown: 'Unknown',
}

function rowStatus(item: RestoreItem) {
  if (item.result) return { label: outcomeLabels[item.result.outcome], tone: item.result.outcome === 'Verified' ? 'success' : 'warning' }
  return { label: statusLabels[item.status], tone: item.status === 'Ready' || item.status === 'AlreadySet' ? 'success' : 'warning' }
}

/** Mount with key={plan_id} so state resets per preview. Preview -> explicit confirm -> per-key results. The plan itself lives in the backend; only its id is sent back. */
export function RestoreDialog({ prepared, onClose }: { prepared: PreparedRestore | null; onClose: () => void }) {
  const capabilities = useAppStore((state) => state.capabilities)
  const [report, setReport] = useState<RestorePlan | null>(null)
  const [applying, setApplying] = useState(false)
  const [error, setError] = useState<CommandError | null>(null)
  const heading = useRef<HTMLHeadingElement>(null)
  const plan = report ?? prepared?.plan
  const ready = prepared?.plan.items.filter((item) => item.status === 'Ready').length ?? 0
  const guided = capabilities?.file_associations.write === 'GuidedWrite'
  const verified = report?.items.filter((item) => item.result?.outcome === 'Verified').length ?? 0
  const pending = report?.items.some((item) => item.result?.outcome === 'PendingUser')

  useEffect(() => { if (report || error) heading.current?.focus() }, [report, error])

  async function confirm() {
    if (!prepared) return
    setApplying(true)
    setError(null)
    try { setReport(await tauri.applyRestore(prepared.plan_id)) } catch (e) { setError(commandError(e)) } finally { setApplying(false) }
  }

  return <Dialog.Root open={!!prepared} onOpenChange={(open) => { if (!open && !applying) onClose() }}>
    <DialogContent onPointerDownOutside={(event) => event.preventDefault()}>
      <Dialog.Title ref={heading} tabIndex={-1} className="dialog-title">
        {report ? 'Restore results' : 'Review restore'}{plan && ` for ${plan.profile_name}`}
      </Dialog.Title>
      <Dialog.Description className="muted dialog-description">
        {report ? 'Each default was applied and checked separately.'
          : guided ? 'Windows asks you to confirm each default in Settings; nothing is changed silently.'
            : 'Nothing has changed yet. Review each default, then confirm to apply the Ready items.'}
      </Dialog.Description>
      {plan && (plan.items.length ? <ul className="diagnostic-list" aria-label="Restore items">
        {plan.items.map((item) => {
          const { label, tone } = rowStatus(item)
          const detail = item.result?.error ?? item.message
          return <li key={`${item.key.kind}:${item.key.value}:${item.key.role}`}>
            <span className="status-pill" data-tone={tone}>{label}</span>
            <div><strong>{associationLabel(item.key)}</strong>
              <p className="muted">{item.plan ? `→ ${item.plan.desired_handler.name}` : ''}{detail ? ` ${detail}` : ''}</p></div>
          </li>
        })}
      </ul> : <StatusMessage status="empty" title="This profile has no entries" />)}
      <div role="status">
        {report && <StatusMessage status={verified === ready && !pending ? 'Verified' : 'Unknown'}
          title={`${verified} of ${ready} applied defaults verified`}
          detail={pending ? 'Finish the pending items in system settings, then check File Types.' : undefined} />}
        {applying && <StatusMessage status="loading" title="Applying defaults…" />}
      </div>
      {error && <StatusMessage status="error" title="Unable to restore" detail={error.message} />}
      <div className="dialog-actions">
        <Dialog.Close asChild><Button disabled={applying}>{report ? 'Close' : 'Cancel'}</Button></Dialog.Close>
        {pending && <Button onClick={() => void tauri.openSystemSettings().catch((e) => setError(commandError(e)))}>Open System Settings</Button>}
        {!report && <Button variant="primary" disabled={applying || !ready} onClick={() => void confirm()}>
          {ready ? `Restore ${ready} default${ready === 1 ? '' : 's'}` : 'Nothing to restore'}</Button>}
      </div>
    </DialogContent>
  </Dialog.Root>
}
