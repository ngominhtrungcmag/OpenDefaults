import { open, save } from '@tauri-apps/plugin-dialog'
import { useState } from 'react'
import { RestoreDialog } from '../components/RestoreDialog'
import { StatusMessage } from '../components/StatusMessage'
import { Button } from '../components/ui/button'
import { commandError, tauri } from '../lib/tauri'
import type { CommandError, PreparedRestore } from '../types/opendefaults'

const filters = [{ name: 'OpenDefaults profile', extensions: ['json'] }]

export function ProfilesScreen() {
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<CommandError | null>(null)
  const [notice, setNotice] = useState<string | null>(null)
  const [prepared, setPrepared] = useState<PreparedRestore | null>(null)

  // A cancelled file dialog resolves to null and is not an error.
  async function run(action: () => Promise<string | null>) {
    setBusy(true)
    setError(null)
    setNotice(null)
    try { setNotice(await action()) } catch (e) { setError(commandError(e)) } finally { setBusy(false) }
  }
  const exportProfile = () => run(async () => {
    const path = await save({ title: 'Export current defaults', defaultPath: 'opendefaults-profile.json', filters })
    return path ? `Exported ${await tauri.exportProfile(path)} defaults to ${path}.` : null
  })
  const importProfile = () => run(async () => {
    const path = await open({ title: 'Import a profile', multiple: false, directory: false, filters })
    if (typeof path === 'string') setPrepared(await tauri.planRestoreFile(path))
    return null
  })

  return <>
    <h1 id="page-title">Profiles</h1>
    <p className="page-description">Reusable configurations for your workflow</p>
    <div className="settings-grid">
      <section className="settings-card">
        <h2>Export current defaults</h2>
        <p className="muted">Save your current defaults to a JSON file you can keep or share. It contains application names and IDs only.</p>
        <Button disabled={busy} onClick={() => void exportProfile()}>Export to file…</Button>
      </section>
      <section className="settings-card">
        <h2>Import a profile</h2>
        <p className="muted">Choose a profile file. You will preview every change before anything is applied.</p>
        <Button disabled={busy} aria-haspopup="dialog" onClick={() => void importProfile()}>Import from file…</Button>
      </section>
    </div>
    {busy && <StatusMessage status="loading" title="Working…" />}
    {error && <StatusMessage status="error" title="Profile action failed" detail={error.message} />}
    {notice && <StatusMessage status="Verified" title="Profile exported" detail={notice} />}
    <RestoreDialog key={prepared?.plan_id} prepared={prepared} onClose={() => setPrepared(null)} />
  </>
}
