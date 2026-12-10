import * as Dialog from '@radix-ui/react-dialog'
import { useCallback, useEffect, useRef, useState } from 'react'
import { RestoreDialog } from '../components/RestoreDialog'
import { StatusMessage } from '../components/StatusMessage'
import { Button } from '../components/ui/button'
import { DialogContent } from '../components/ui/dialog'
import { commandError, tauri } from '../lib/tauri'
import type { BackupInfo, CommandError, PreparedRestore } from '../types/opendefaults'

const when = (iso: string) => new Date(iso).toLocaleString()

export function BackupsScreen() {
  const [backups, setBackups] = useState<BackupInfo[] | null>(null)
  const [error, setError] = useState<CommandError | null>(null)
  const [busy, setBusy] = useState(false)
  const [prepared, setPrepared] = useState<PreparedRestore | null>(null)
  const [toDelete, setToDelete] = useState<BackupInfo | null>(null)
  const create = useRef<HTMLButtonElement>(null)

  const load = useCallback(async () => {
    try { setBackups(await tauri.listBackups()); setError(null) } catch (e) { setError(commandError(e)) }
  }, [])
  useEffect(() => {
    tauri.listBackups().then(setBackups, (e) => setError(commandError(e)))
  }, [])

  // Runs one backend action; errors surface in the page alert and the list is reloaded.
  async function run(action: () => Promise<unknown>) {
    setBusy(true)
    setError(null)
    try { await action() } catch (e) { setError(commandError(e)); return false } finally { setBusy(false) }
    await load()
    return true
  }

  return <>
    <h1 id="page-title">Backups</h1>
    <p className="page-description">Save and review snapshots of your settings</p>
    <div className="table-toolbar">
      <Button ref={create} variant="primary" disabled={busy} onClick={() => void run(() => tauri.createBackup())}>Create snapshot</Button>
    </div>
    {error && <StatusMessage status="error" title="Backup action failed" detail={error.message}>
      <Button onClick={() => void load()}>Retry</Button>
    </StatusMessage>}
    {busy && <StatusMessage status="loading" title="Working…" />}
    {!backups && !error && <StatusMessage status="loading" title="Loading snapshots…" />}
    {backups && !backups.length && <StatusMessage status="empty" title="No snapshots yet" detail="Create a snapshot to save your current defaults." />}
    {!!backups?.length && <div className="table-card">
      <table className="data-table" aria-label="Snapshots">
        <thead><tr><th scope="col">Snapshot</th><th scope="col">Defaults</th><th scope="col">Actions</th></tr></thead>
        <tbody>{backups.map((backup) => <tr key={backup.id}>
          <th scope="row"><strong>{backup.name}</strong><div className="caption muted">{when(backup.created_at)}</div></th>
          <td>{backup.entries}</td>
          <td className="pending-actions">
            <Button disabled={busy} aria-label={`Preview restore of ${backup.name} from ${when(backup.created_at)}`}
              onClick={() => void run(async () => setPrepared(await tauri.planRestoreBackup(backup.id)))}>Preview restore</Button>
            <Button disabled={busy} aria-label={`Delete ${backup.name} from ${when(backup.created_at)}`}
              onClick={() => setToDelete(backup)}>Delete</Button>
          </td>
        </tr>)}</tbody>
      </table>
    </div>}
    <RestoreDialog key={prepared?.plan_id} prepared={prepared} onClose={() => setPrepared(null)} />
    <Dialog.Root open={!!toDelete} onOpenChange={(open) => { if (!open) setToDelete(null) }}>
      <DialogContent onCloseAutoFocus={(event) => { event.preventDefault(); create.current?.focus() }}>
        <Dialog.Title className="dialog-title">Delete this snapshot?</Dialog.Title>
        <Dialog.Description className="muted dialog-description">
          {toDelete && `${toDelete.name} from ${when(toDelete.created_at)} (${toDelete.entries} defaults) will be permanently removed. Your current defaults are not changed.`}
        </Dialog.Description>
        <div className="dialog-actions">
          <Dialog.Close asChild><Button>Cancel</Button></Dialog.Close>
          <Button variant="primary" onClick={() => {
            const target = toDelete
            setToDelete(null)
            if (target) void run(() => tauri.deleteBackup(target.id))
          }}>Delete snapshot</Button>
        </div>
      </DialogContent>
    </Dialog.Root>
  </>
}
