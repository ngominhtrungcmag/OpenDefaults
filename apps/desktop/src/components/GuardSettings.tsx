import { useEffect, useId, useState } from 'react'
import { associationLabel } from '../lib/presentation'
import { commandError, tauri } from '../lib/tauri'
import { useGuardStore } from '../store/useGuardStore'
import type { BackupInfo, CommandError } from '../types/opendefaults'
import { StatusMessage } from './StatusMessage'
import { Button } from './ui/button'

const intervals = [1, 5, 10, 15, 30, 60, 360, 1440]
const intervalLabel = (minutes: number) => minutes >= 60 && minutes % 60 === 0 ? `${minutes / 60} h` : `${minutes} min`

export function GuardSettingsSection() {
  const { guard, busy, error, load, save, checkNow } = useGuardStore()
  const [backups, setBackups] = useState<BackupInfo[] | null>(null)
  const [backupError, setBackupError] = useState<CommandError | null>(null)
  const id = useId()
  useEffect(() => {
    void load()
    tauri.listBackups().then(setBackups).catch((e) => setBackupError(commandError(e)))
  }, [load])
  const settings = guard?.settings
  const status = guard?.status
  return <section className="settings-card" aria-labelledby={`${id}-title`}>
    <h2 id={`${id}-title`}>Default Guard</h2>
    <p className="muted">Off by default. Compares your defaults with a baseline snapshot and tells you about drift. It never restores anything without your confirmation.</p>
    {!guard && !error && <StatusMessage status="loading" title="Loading Default Guard…" />}
    {error && <StatusMessage status="error" title="Default Guard is unavailable" detail={error.message}>
      <Button disabled={busy} onClick={() => void load()}>Retry</Button>
    </StatusMessage>}
    {settings && <>
      <div className="form-row">
        <label htmlFor={`${id}-baseline`}>Baseline snapshot</label>
        <select id={`${id}-baseline`} value={settings.baseline_id ?? ''} disabled={busy || !backups}
          onChange={(event) => void save({ ...settings, enabled: event.target.value ? settings.enabled : false, baseline_id: event.target.value || null })}>
          <option value="">Choose a snapshot…</option>
          {backups?.map((backup) => <option key={backup.id} value={backup.id}>
            {backup.name} · {new Date(backup.created_at).toLocaleString()} · {backup.entries} defaults</option>)}
        </select>
        {backupError && <p role="alert" className="muted">Snapshots unavailable: {backupError.message}</p>}
        {backups?.length === 0 && <p className="muted">No snapshots yet. Create one in Backups first.</p>}
      </div>
      <div className="form-row">
        <label htmlFor={`${id}-interval`}>Check every</label>
        <select id={`${id}-interval`} value={settings.interval_minutes} disabled={busy}
          onChange={(event) => void save({ ...settings, interval_minutes: Number(event.target.value) })}>
          {[...new Set([...intervals, settings.interval_minutes])].sort((a, b) => a - b)
            .map((minutes) => <option key={minutes} value={minutes}>{intervalLabel(minutes)}</option>)}
        </select>
      </div>
      <label className="form-row">
        <span><input type="checkbox" checked={settings.enabled} disabled={busy || !settings.baseline_id}
          onChange={(event) => void save({ ...settings, enabled: event.target.checked })} /> Enable Default Guard</span>
        <span className="caption muted">{settings.baseline_id ? 'Closing the window keeps OpenDefaults running in the tray.' : 'Choose a baseline snapshot to enable.'}</span>
      </label>
      <Button disabled={busy || !settings.baseline_id} onClick={() => void checkNow()}>Check now</Button>
      <div role="status">
        {busy && <StatusMessage status="loading" title="Checking defaults…" />}
        {!busy && status?.error && <StatusMessage status="error" title="Last check failed" detail={status.error} />}
        {!busy && !status?.error && status?.checked_at && (status.drifted.length
          ? <StatusMessage status="Unknown" title={`${status.drifted.length} drifted since ${new Date(status.checked_at).toLocaleString()}`}>
            <ul className="plan-warnings">{status.drifted.map((item) => <li key={`${item.key.kind}:${item.key.value}:${item.key.role}`}>{associationLabel(item.key)}</li>)}</ul>
          </StatusMessage>
          : <StatusMessage status="Verified" title="No drift" detail={`Checked ${new Date(status.checked_at).toLocaleString()}.`} />)}
        {!busy && !status?.error && !status?.checked_at && <p className="muted">Not checked yet.</p>}
      </div>
    </>}
  </section>
}
