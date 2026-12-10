import { listen } from '@tauri-apps/api/event'
import { open } from '@tauri-apps/plugin-dialog'
import { useEffect, useRef, useState } from 'react'
import { StatusMessage } from '../components/StatusMessage'
import { Button } from '../components/ui/button'
import { commandError, tauri } from '../lib/tauri'
import { useAppStore } from '../store/useAppStore'
import type { CommandError } from '../types/opendefaults'

const modes: [string, string][] = [
  ['full', 'Everything: all profiles, IDEs, runtimes, apps, AI tools'],
  ['minimal', 'Core CLI tools, Git, GitHub CLI, mise, VS Code'],
  ['dotnet', '.NET SDK, Rider, Docker/Colima, Kubernetes, database apps'],
  ['frontend', 'Node.js, Chrome, VS Code frontend extensions'],
  ['mobile', '.NET SDK, Android Studio, Node.js'],
  ['devops', 'Docker CLI, Colima, kubectl, Helm, database/API apps'],
  ['python', 'uv, Python 3.13, editor extensions'],
  ['ai', 'Codex, Claude Code, ChatGPT, Claude, Cursor'],
  ['everyday', 'Desktop utilities, Chrome, Node.js, terminal'],
  ['custom', 'Pick package profiles yourself'],
]
const profiles = ['dotnet', 'frontend', 'mobile', 'devops', 'python', 'apps', 'terminal', 'ide', 'ai-codex', 'ai-claude', 'ai-google', 'ai-desktop']
const dirKey = 'opendefaults.setupDir'

export function SetupScreen() {
  const platform = useAppStore((s) => s.capabilities?.platform)
  const [dir, setDir] = useState(() => localStorage.getItem(dirKey) ?? '')
  const [mode, setMode] = useState('frontend')
  const [picked, setPicked] = useState<string[]>([])
  const [ai, setAi] = useState('default')
  const [lines, setLines] = useState<string[]>([])
  const [running, setRunning] = useState(false)
  const [exit, setExit] = useState<number | null>(null)
  const [error, setError] = useState<CommandError | null>(null)
  const [confirm, setConfirm] = useState(false)
  const log = useRef<HTMLPreElement>(null)

  useEffect(() => {
    const subs = [
      listen<string>('setup-log', (e) => setLines((l) => [...l.slice(-2000), e.payload])),
      listen<number>('setup-done', (e) => { setRunning(false); setExit(e.payload) }),
    ]
    return () => { subs.forEach((s) => void s.then((off) => off(), () => undefined)) }
  }, [])
  useEffect(() => { log.current?.scrollTo?.(0, log.current.scrollHeight) }, [lines])

  async function run(dryRun: boolean) {
    setError(null); setExit(null); setLines([]); setConfirm(false); setRunning(true)
    try { await tauri.runSetup({ dir: dir || null, mode, profiles: picked, ai: ai === 'default' ? null : ai, dryRun }) }
    catch (e) { setRunning(false); setError(commandError(e)) }
  }
  async function choose() {
    const path = await open({ directory: true, title: 'Choose the macbook-dev-setup-2026 folder' }).catch(() => null)
    if (typeof path === 'string') { setDir(path); localStorage.setItem(dirKey, path) }
  }

  if (platform && platform !== 'MacOs') return <>
    <h1 id="page-title">Setup</h1>
    <StatusMessage status="Unsupported" title="MacBook setup is only available on macOS" />
  </>

  return <>
    <h1 id="page-title">Setup</h1>
    <p className="page-description">Install apps, dev tools and AI agents with macbook-dev-setup</p>
    <section className="table-card" style={{ padding: 16 }}>
      <fieldset disabled={running}>
        <legend>Mode</legend>
        <div role="radiogroup" aria-label="Setup mode" className="candidate-list">
          {modes.map(([id, text]) => <label key={id} className="candidate" style={{ display: 'flex', gap: 8, cursor: 'pointer' }}>
            <input type="radio" name="mode" checked={mode === id} onChange={() => setMode(id)} />
            <span><strong>{id}</strong><small className="muted">{text}</small></span>
          </label>)}
        </div>
        {mode === 'custom' && <div role="group" aria-label="Package profiles" className="category-tabs">
          {profiles.map((p) => <label key={p}><input type="checkbox" checked={picked.includes(p)}
            onChange={(e) => setPicked(e.target.checked ? [...picked, p] : picked.filter((x) => x !== p))} /> {p}</label>)}
        </div>}
        <label>AI tools:{' '}
          <select value={ai} onChange={(e) => setAi(e.target.value)}>
            <option value="default">Mode default</option><option value="with">Include AI</option><option value="skip">Skip AI</option>
          </select>
        </label>
        <p className="caption muted">Installer: {dir || 'Homebrew command (macbook-dev-setup)'}{' '}
          <Button onClick={() => void choose()}>Choose folder…</Button>
          {dir && <Button onClick={() => { setDir(''); localStorage.removeItem(dirKey) }}>Use Homebrew</Button>}
        </p>
      </fieldset>
      <div className="dialog-actions">
        {running && <Button onClick={() => void tauri.cancelSetup()}>Cancel</Button>}
        <Button disabled={running || (mode === 'custom' && !picked.length)} onClick={() => void run(true)}>Preview (dry run)</Button>
        {confirm
          ? <Button variant="primary" disabled={running} onClick={() => void run(false)}>Confirm install</Button>
          : <Button variant="primary" disabled={running || (mode === 'custom' && !picked.length)} onClick={() => setConfirm(true)}>Install…</Button>}
      </div>
      {confirm && <p className="caption muted">This installs real software and may update dependencies. Review the preview first. Admin prompts cannot be answered here; run the installer in Terminal if one is needed.</p>}
    </section>
    {error && <StatusMessage status="error" title="Unable to start setup" detail={error.message} />}
    {exit !== null && <StatusMessage status={exit === 0 ? 'Verified' : 'Failed'} title={exit === 0 ? 'Finished' : `Exited with code ${exit}`} />}
    {(running || lines.length > 0) && <pre ref={log} role="log" aria-label="Installer output" className="table-card"
      style={{ maxHeight: 360, overflow: 'auto', padding: 12, fontSize: 12, whiteSpace: 'pre-wrap' }}>{lines.join('\n')}</pre>}
  </>
}
