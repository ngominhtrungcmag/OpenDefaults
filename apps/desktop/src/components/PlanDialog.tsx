import * as Dialog from '@radix-ui/react-dialog'
import { ArrowRight } from 'lucide-react'
import { useEffect, useRef } from 'react'
import { associationLabel, canWrite, capabilityLabels } from '../lib/presentation'
import { useAppStore } from '../store/useAppStore'
import type { ApplicationRef, PickerRequest } from '../types/opendefaults'
import { StatusMessage } from './StatusMessage'
import { Button } from './ui/button'

export function PlanDialog({ request, app, onChooseAnother }: {
  request: PickerRequest
  app: ApplicationRef
  onChooseAnother: () => void
}) {
  const {
    preparedPlan, planLoading, applying, verifying, changeResult, changeError,
    applyPlan, verify, openSettings, preparePlan,
  } = useAppStore()
  const heading = useRef<HTMLHeadingElement>(null)
  const busy = planLoading || applying || verifying
  const plan = preparedPlan?.plan
  const outcome = changeResult?.outcome
  const guided = plan?.capability.write === 'GuidedWrite'
  const windows = request.platform === 'Windows'
  const settings = windows ? 'Windows Settings' : 'System Settings'
  const canVerify = outcome && ['PendingUser', 'Requested', 'Unknown', 'Conflict'].includes(outcome)
  const canRetry = outcome === 'Failed' || outcome === 'Conflict' || (changeError && !canVerify)
  const canOpenSettings = guided && (outcome === 'PendingUser' || outcome === 'Conflict' || outcome === 'Unknown' || outcome === 'Failed')
  const confirm = plan && !outcome && !changeError && canWrite(plan.capability.write)
  const result = useRef<HTMLDivElement>(null)

  useEffect(() => { heading.current?.focus() }, [])
  useEffect(() => {
    if (busy || outcome || changeError) result.current?.focus()
  }, [busy, outcome, changeError])

  return <>
    <Dialog.Title ref={heading} tabIndex={-1} className="dialog-title">Review change for {associationLabel(request.row.key)}</Dialog.Title>
    <Dialog.Description className="muted dialog-description">
      {guided ? `Confirm to open ${settings}. Select ${plan.desired_handler.name} there, then return to verify.`
        : 'Review the current default, requested app, and affected types before confirming.'}
    </Dialog.Description>
    {plan && <>
      <div className="plan-handlers">
        <dl><dt>Current default</dt><dd>{plan.observed_before ? (plan.observed_before.handler?.name ?? 'No default observed') : 'Unknown'}</dd></dl>
        <ArrowRight size={18} className="muted" aria-hidden="true" />
        <dl><dt>Requested default</dt><dd>{plan.desired_handler.name}</dd></dl>
      </div>
      <div className="plan-section space-y-2">
        <span className="badge">{capabilityLabels[plan.capability.write]}</span>
        {plan.capability.notes && <p className="muted">{plan.capability.notes}</p>}
        {!!plan.native_affected_keys.length && <section>
          <h2>{plan.native_affected_keys.length > 1 ? 'Shared type impact' : 'Affected native key'}</h2>
          <ul className="affected-keys">{plan.native_affected_keys.map((key) => <li key={key}>{key}</li>)}</ul>
        </section>}
        {!!plan.warnings.length && <ul className="plan-warnings">{plan.warnings.map((warning) => <li key={warning}>{warning}</li>)}</ul>}
      </div>
      {!canWrite(plan.capability.write) && <StatusMessage status="Unsupported" detail={plan.capability.notes} />}
    </>}
    <div ref={result} tabIndex={-1} className="plan-result">
      {busy && <StatusMessage status="loading" title={verifying ? 'Verifying default…' : applying ? 'Waiting for the operating system…' : 'Preparing change…'} />}
      {!busy && changeError && <StatusMessage status={changeError.code === 'unsupported' ? 'Unsupported' : 'error'}
        title={changeError.code !== 'unsupported' ? 'Unable to complete the request' : undefined} detail={changeError.message} />}
      {!busy && outcome && <StatusMessage status={outcome} detail={changeResult.error} />}
    </div>
    <div className="dialog-actions">
      <Dialog.Close asChild><Button disabled={applying || verifying}>{outcome || changeError ? 'Close' : 'Cancel'}</Button></Dialog.Close>
      {canOpenSettings && <Button disabled={busy} onClick={() => void openSettings(request.row.key)}>Open System Settings</Button>}
      {!plan && changeError && <Button onClick={onChooseAnother}>Choose another app</Button>}
      {canRetry && changeError?.code !== 'unsupported' && <Button disabled={busy}
        onClick={() => void preparePlan(request.row.key, app.native_id)}>Retry</Button>}
      {canVerify && <Button variant="primary" disabled={busy} onClick={() => void verify()}>Verify</Button>}
      {confirm && <Button variant="primary" disabled={busy} onClick={() => void applyPlan()}>{guided ? `Open ${settings}` : 'Confirm'}</Button>}
    </div>
  </>
}
