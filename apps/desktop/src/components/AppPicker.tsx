import * as Dialog from '@radix-ui/react-dialog'
import { AppWindow, ChevronDown, ExternalLink, ShieldOff } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { associationLabel, canWrite, normalizedAppId, sameAssociationKey } from '../lib/presentation'
import { commandError, tauri } from '../lib/tauri'
import { useAppStore } from '../store/useAppStore'
import type { ApplicationRef, Capability, CommandError, ObservedAssociation, PickerRequest, PlatformKind } from '../types/opendefaults'
import { PlanDialog } from './PlanDialog'
import { StatusMessage } from './StatusMessage'
import { Button } from './ui/button'

export type OpenPicker = (request: PickerRequest, trigger: HTMLButtonElement) => void

export function AppPicker({ row, capability, platform, open }: {
  row: ObservedAssociation
  capability?: Capability
  platform?: PlatformKind
  open: OpenPicker
}) {
  const keyLabel = associationLabel(row.key)
  const handler = row.handler?.name ?? 'No default observed'
  if (!platform || !canWrite(capability?.write)) return <div className="unsupported-picker">
    <span>{handler}</span>
    <span className="caption muted inline-icon"><ShieldOff size={14} aria-hidden="true" />
      {capability?.notes || (capability ? 'Changes unsupported' : 'Change capability unavailable')}
    </span>
  </div>

  const guided = capability?.write === 'GuidedWrite'
  const settings = platform === 'Windows' ? 'Windows Settings' : 'System Settings'
  return <div>
    <Button className="picker-trigger" aria-haspopup="dialog"
      aria-label={guided ? `Change ${keyLabel} in ${settings}…` : `Default app for ${keyLabel}: ${handler}`}
      onClick={(event) => open({ row, guided, platform }, event.currentTarget)}>
      <span>{guided ? `Change in ${settings}…` : handler}</span>
      {guided ? <ExternalLink size={16} aria-hidden="true" /> : <ChevronDown size={16} aria-hidden="true" />}
    </Button>
    {guided && <div className="caption muted picker-current">Current: {handler}</div>}
  </div>
}

interface CandidateState { apps?: ApplicationRef[]; error?: CommandError }

export function AppPickerDialog({ request, initialApp }: { request: PickerRequest; initialApp?: ApplicationRef }) {
  const { row, guided, platform } = request
  const [candidates, setCandidates] = useState<CandidateState>({})
  const [attempt, setAttempt] = useState(0)
  const [selected, setSelected] = useState<ApplicationRef | null>(initialApp ?? null)
  const heading = useRef<HTMLHeadingElement>(null)
  const returning = useRef(false)
  const {
    apps, appsLoaded, associations, loading, error, applying, changeError, changeResult,
    preparePlan, clearChange, openSettings, refresh,
  } = useAppStore()

  useEffect(() => {
    let active = true
    void tauri.compatibleApps(row.key).then(
      (apps) => { if (active) setCandidates({ apps: apps.filter((app) => app.available) }) },
      (error: unknown) => { if (active) setCandidates({ error: commandError(error) }) },
    )
    return () => { active = false }
  }, [row.key, attempt])

  useEffect(() => {
    if (!selected && returning.current) {
      heading.current?.focus()
      returning.current = false
    }
  }, [selected])

  if (selected) return <PlanDialog request={request} app={selected} onChooseAnother={() => {
    returning.current = true
    clearChange()
    setSelected(null)
  }} />

  const currentRow = associations.find((current) => sameAssociationKey(current.key, row.key)) ?? row
  const currentId = currentRow.handler ? normalizedAppId(currentRow.handler.native_id, platform) : undefined
  const installedIds = appsLoaded && !error.apps
    ? new Set(apps.filter((app) => app.available).map((app) => normalizedAppId(app.native_id, platform))) : null
  const alternatives = candidates.apps?.filter((app) => {
    const id = normalizedAppId(app.native_id, platform)
    return id !== currentId && (!installedIds || installedIds.has(id))
  })
  const settings = platform === 'Windows' ? 'Windows Settings' : 'System Settings'
  const showSettings = guided && (alternatives?.length === 0 || candidates.error || applying || changeError || changeResult)
  const outcome = changeResult?.outcome
  const pending = outcome === 'PendingUser' || outcome === 'Requested'
  return <>
    <Dialog.Title ref={heading} tabIndex={-1} className="dialog-title">Choose an app for {associationLabel(row.key)}</Dialog.Title>
    <Dialog.Description className="muted dialog-description">
      {showSettings ? `You can choose a default app in ${settings}.`
        : guided ? 'Choose the app you plan to select in system settings.' : 'Choose an installed app to preview the change.'}
    </Dialog.Description>
    <p className="current-handler"><AppWindow size={18} aria-hidden="true" />
      Current default: {currentRow.handler?.name ?? 'No default observed'}</p>
    {candidates.error ? <StatusMessage status="error" title="Unable to find compatible apps" detail={candidates.error.message}>
      <Button onClick={() => { setCandidates({}); setAttempt(attempt + 1) }}>Retry</Button>
    </StatusMessage> : !alternatives ? <StatusMessage status="loading" title="Loading compatible apps…" />
      : alternatives.length === 0 ? <StatusMessage status="empty" title="No other compatible apps found" />
      : <ul className="candidate-list">{alternatives.map((app) => <li key={app.native_id}>
        <Button className="candidate" disabled={applying} onClick={() => { setSelected(app); void preparePlan(row.key, app.native_id) }}>
          <AppWindow size={18} aria-hidden="true" />
          <span><strong>{app.name}</strong><small className="muted">{app.native_id}</small></span>
        </Button>
      </li>)}</ul>}
    {showSettings && <>
      {applying ? <StatusMessage status="loading" title={`Opening ${settings}…`} />
        : changeError ? <StatusMessage status="error" title={`Unable to open ${settings}`} detail={changeError.message} />
        : outcome && <StatusMessage status={outcome} detail={pending
          ? `Choose the default app in ${settings}, then return and refresh to see the current default.` : changeResult.error} />}
      {error.associations && <StatusMessage status="error" title="Unable to refresh the current default" detail={error.associations.message} />}
    </>}
    <div className="dialog-actions">
      <Dialog.Close asChild><Button disabled={applying}>{outcome || changeError ? 'Close' : 'Cancel'}</Button></Dialog.Close>
      {showSettings && <>
        {(outcome || changeError) && <Button disabled={applying || loading} onClick={() => void refresh(true)}>
          {loading ? 'Refreshing…' : 'Refresh'}
        </Button>}
        <Button variant="primary" disabled={applying} onClick={() => void openSettings(row.key)}>Open {settings}</Button>
      </>}
    </div>
  </>
}
