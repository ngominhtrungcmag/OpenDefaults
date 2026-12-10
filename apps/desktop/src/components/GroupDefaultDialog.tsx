import * as Dialog from '@radix-ui/react-dialog'
import { AppWindow, Layers } from 'lucide-react'
import { open as browse } from '@tauri-apps/plugin-dialog'
import { useMemo, useState } from 'react'
import { associationLabel } from '../lib/presentation'
import { commandError, tauri } from '../lib/tauri'
import { useAppStore } from '../store/useAppStore'
import type { ApplicationRef, Category } from '../types/opendefaults'
import { StatusMessage } from './StatusMessage'
import { Button } from './ui/button'
import { DialogContent } from './ui/dialog'

// Like Finder's "Always Open With": pick one app, apply it to every file type of the selected category.
export function GroupDefaultButton({ category }: { category: Category }) {
  const [open, setOpen] = useState(false)
  const capabilities = useAppStore((s) => s.capabilities)
  if (capabilities?.file_associations.write !== 'DirectWrite') return null
  return <Dialog.Root open={open} onOpenChange={setOpen}>
    <Button aria-haspopup="dialog" onClick={() => setOpen(true)}><Layers size={16} aria-hidden="true" />Set default for a group…</Button>
    <DialogContent>{open && <GroupDialog initial={category === 'All' ? 'Code' : category} />}</DialogContent>
  </Dialog.Root>
}

const groups: Exclude<Category, 'All'>[] = ['Code', 'Media', 'Documents', 'Archives']

function GroupDialog({ initial }: { initial: Category }) {
  const [category, setCategory] = useState<Category>(initial)
  const [notice, setNotice] = useState('')
  const { associations, apps, refresh } = useAppStore()
  const [recommendedOnly, setRecommendedOnly] = useState(true)
  const [query, setQuery] = useState('')
  const [selected, setSelected] = useState<ApplicationRef | null>(null)
  const [busy, setBusy] = useState(false)
  const [failed, setFailed] = useState<string[] | null>(null)

  const rows = useMemo(() => associations.filter((r) => r.key.kind !== 'Protocol'
    && r.category?.toLowerCase() === category.toLowerCase()), [associations, category])
  const types = useMemo(() => new Set(rows.map((r) => r.native_type)), [rows])
  const list = apps.filter((a) => a.available
    && (!recommendedOnly || a.supported_types.some((t) => types.has(t)))
    && a.name.toLowerCase().includes(query.trim().toLowerCase()))

  async function other() {
    const path = await browse({ defaultPath: '/Applications', filters: [{ name: 'Application', extensions: ['app'] }] }).catch(() => null)
    if (typeof path !== 'string') return
    const name = path.split('/').pop()!.replace(/\.app$/i, '').toLowerCase()
    const app = apps.find((a) => a.available && a.name.toLowerCase() === name)
    if (app) { setSelected(app); setNotice(''); setRecommendedOnly(false); setQuery('') } else setNotice('That application is not in the scanned list (/Applications, ~/Applications).')
  }

  async function apply() {
    if (!selected) return
    setBusy(true)
    const bad: string[] = []
    for (const row of rows) {
      const label = associationLabel(row.key)
      try {
        const { plan_id } = await tauri.planChange(row.key, selected.native_id)
        const { outcome, error } = await tauri.applyChange(plan_id)
        if (outcome !== 'Verified' && outcome !== 'Requested') bad.push(`${label}: ${error ?? outcome}`)
      } catch (e) { bad.push(`${label}: ${commandError(e).message}`) }
    }
    setFailed(bad)
    setBusy(false)
    void refresh(true)
  }

  return <>
    <Dialog.Title className="dialog-title">Choose an app for a group of file types</Dialog.Title>
    <label>Group:{' '}<select value={category} onChange={(e) => setCategory(e.target.value as Category)}>
      {groups.map((g) => <option key={g}>{g}</option>)}
    </select></label>
    <Dialog.Description className="muted dialog-description">
      The selected app becomes the default for {rows.length} file types ({rows.map((r) => associationLabel(r.key)).slice(0, 8).join(', ')}{rows.length > 8 ? '…' : ''}).
    </Dialog.Description>
    {failed ? <StatusMessage status={failed.length ? 'Failed' : 'Verified'}
      title={`${rows.length - failed.length} of ${rows.length} updated`} detail={failed.join('; ') || undefined} />
    : <>
      <div className="table-toolbar">
        <input className="search-field" type="search" aria-label="Search applications" placeholder="Search"
          value={query} onChange={(e) => setQuery(e.target.value)} />
        <Button onClick={() => void other()}>Other…</Button>
        <label>Enable:{' '}
          <select value={recommendedOnly ? 'rec' : 'all'} onChange={(e) => setRecommendedOnly(e.target.value === 'rec')}>
            <option value="rec">Recommended Applications</option>
            <option value="all">All Applications</option>
          </select>
        </label>
      </div>
      {notice && <StatusMessage status="error" detail={notice} />}
      {list.length === 0 ? <StatusMessage status="empty" title="No matching applications" />
        : <ul className="candidate-list" role="listbox" aria-label="Applications">{list.map((app) => <li key={app.native_id}>
          <Button className="candidate" role="option" aria-selected={selected?.native_id === app.native_id}
            variant={selected?.native_id === app.native_id ? 'primary' : undefined} onClick={() => setSelected(app)}>
            <AppWindow size={18} aria-hidden="true" />
            <span><strong>{app.name}</strong><small className="muted">{app.native_id}</small></span>
          </Button>
        </li>)}</ul>}
    </>}
    <div className="dialog-actions">
      <Dialog.Close asChild><Button disabled={busy}>{failed ? 'Close' : 'Cancel'}</Button></Dialog.Close>
      {!failed && <Button variant="primary" disabled={!selected || busy || !rows.length} onClick={() => void apply()}>
        {busy ? 'Applying…' : `Always open ${category} with ${selected?.name ?? '…'}`}
      </Button>}
    </div>
  </>
}
