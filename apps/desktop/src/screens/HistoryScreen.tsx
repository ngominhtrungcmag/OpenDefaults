import * as Dialog from '@radix-ui/react-dialog'
import { ArrowRight } from 'lucide-react'
import { useCallback, useEffect, useRef, useState } from 'react'
import { PlanDialog } from '../components/PlanDialog'
import { SearchField } from '../components/SearchField'
import { StatusMessage } from '../components/StatusMessage'
import { Button } from '../components/ui/button'
import { DialogContent } from '../components/ui/dialog'
import { associationLabel } from '../lib/presentation'
import { commandError, tauri } from '../lib/tauri'
import { useAppStore } from '../store/useAppStore'
import type { ApplicationRef, CommandError, HistoryEntry, PickerRequest } from '../types/opendefaults'

const when = (iso: string) => new Date(iso).toLocaleString()
const sourceLabel = { desktop: 'Desktop', cli: 'CLI', restore: 'Restore' }

export function HistoryScreen() {
  const [entries, setEntries] = useState<HistoryEntry[] | null>(null)
  const [error, setError] = useState<CommandError | null>(null)
  const [undo, setUndo] = useState<{ entry: HistoryEntry; request: PickerRequest } | null>(null)
  const trigger = useRef<HTMLButtonElement | null>(null)
  const { searchQuery, capabilities, applying, verifying, prepareUndo, closeChange } = useAppStore()
  const platform = capabilities?.platform

  const load = useCallback(async () => {
    try { setEntries(await tauri.listHistory()); setError(null) } catch (e) { setError(commandError(e)) }
  }, [])
  useEffect(() => {
    tauri.listHistory().then(setEntries, (e) => setError(commandError(e)))
  }, [])

  const query = searchQuery.trim().toLowerCase()
  const rows = entries?.filter((entry) => !query || [entry.key.value, associationLabel(entry.key), entry.before?.name, entry.after?.name]
    .some((value) => value?.toLowerCase().includes(query)))

  function openUndo(entry: HistoryEntry, button: HTMLButtonElement) {
    if (!platform) return
    trigger.current = button
    setUndo({ entry, request: {
      row: { key: entry.key, category: null, description: null, native_type: null, handler: null, source: 'history', observed_at: entry.timestamp, confidence: 'Low' },
      guided: false, platform,
    } })
    void prepareUndo(entry.id)
  }
  function close() {
    if (!undo || applying || verifying) return
    closeChange(undo.request)
    setUndo(null)
    void load()
  }
  const before = undo?.entry.before
  const target: ApplicationRef | null = before ? { ...before, executable_path: null, version: null, available: true, supported_types: [] } : null

  return <>
    <h1 id="page-title">History</h1>
    <p className="page-description">Review changes and their verification status</p>
    <div className="table-toolbar"><SearchField label="Search history by file type or protocol" /></div>
    {error && <StatusMessage status="error" title="Unable to load history" detail={error.message}>
      <Button onClick={() => void load()}>Retry</Button>
    </StatusMessage>}
    {!entries && !error && <StatusMessage status="loading" title="Loading history…" />}
    {entries && !entries.length && <StatusMessage status="empty" title="No changes yet" detail="Changes you apply from OpenDefaults appear here." />}
    {!!entries?.length && !rows?.length && <StatusMessage status="empty" title="No matching changes" />}
    {!!rows?.length && <div className="table-card">
      <table className="data-table" aria-label="Change history">
        <thead><tr><th scope="col">Change</th><th scope="col">Result</th><th scope="col">Source</th><th scope="col">Actions</th></tr></thead>
        <tbody>{rows.map((entry) => {
          const label = associationLabel(entry.key)
          return <tr key={entry.id}>
            <th scope="row">
              <strong>{label}</strong>
              <div className="caption muted inline-icon">{entry.before?.name ?? 'No default'} <ArrowRight size={12} aria-hidden="true" /> {entry.after?.name ?? 'No default'}</div>
              <div className="caption muted">{when(entry.timestamp)}</div>
            </th>
            <td><span className="badge">{entry.outcome}</span></td>
            <td>{sourceLabel[entry.source]}</td>
            <td className="pending-actions">
              <Button disabled={!entry.before || !platform || applying || verifying} aria-haspopup="dialog"
                title={entry.before ? undefined : 'No previous default to return to'}
                aria-label={`Undo change for ${label} from ${when(entry.timestamp)}`}
                onClick={(event) => openUndo(entry, event.currentTarget)}>Undo</Button>
            </td>
          </tr>
        })}</tbody>
      </table>
    </div>}
    <Dialog.Root open={!!undo} onOpenChange={(open) => { if (!open) close() }}>
      <DialogContent onCloseAutoFocus={(event) => { event.preventDefault(); if (trigger.current?.isConnected) trigger.current.focus() }}
        onPointerDownOutside={(event) => event.preventDefault()}>
        {undo && target && <PlanDialog request={undo.request} app={target} onChooseAnother={close} />}
      </DialogContent>
    </Dialog.Root>
  </>
}
