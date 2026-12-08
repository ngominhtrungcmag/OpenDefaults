import { useId } from 'react'
import { StatusMessage } from '../components/StatusMessage'
import { Button } from '../components/ui/button'
import { capabilityLabels, platformLabel } from '../lib/presentation'
import { useAppStore } from '../store/useAppStore'
import { useThemeStore } from '../store/useThemeStore'

export function SettingsScreen() {
  const { theme, setTheme } = useThemeStore()
  const { capabilities, doctor, error, loading, refresh } = useAppStore()
  const discoveryError = error.capabilities ?? error.doctor
  const appearance = useId()
  return <>
    <h1 id="page-title">Settings</h1>
    <div className="settings-grid">
      <section className="settings-card">
        <h2><label htmlFor={appearance}>Appearance</label></h2>
        <select id={appearance} value={theme} onChange={(event) => {
          const value = event.target.value
          if (value === 'system' || value === 'light' || value === 'dark') setTheme(value)
        }}>
          <option value="system">System</option><option value="light">Light</option><option value="dark">Dark</option>
        </select>
      </section>
      <section className="settings-card">
        <h2>Operating system capabilities</h2>
        {loading && !capabilities && <StatusMessage status="loading" title="Loading capabilities…" />}
        {discoveryError && <StatusMessage status="error" title="Some system information is unavailable" detail={discoveryError.message}>
          <Button disabled={loading} onClick={() => void refresh()}>Retry</Button>
        </StatusMessage>}
        {capabilities && !error.capabilities && <>
          <p className="muted">{platformLabel(capabilities.platform)} {capabilities.os_version}</p>
          <dl className="capabilities">
            <div><dt>Application discovery</dt><dd>{capabilities.discovery ? 'Supported' : 'Unsupported'}</dd></div>
            {([
              ['File associations', capabilities.file_associations], ['Protocol handlers', capabilities.protocol_handlers],
            ] as const).map(([label, capability]) => <div key={label}>
              <dt>{label}</dt><dd>{capabilityLabels[capability.write]} · {capability.read ? 'Readable' : 'Read unsupported'}
                {capability.notes && <p className="caption muted">{capability.notes}</p>}</dd>
            </div>)}
          </dl>
          {!!capabilities.notes.length && <ul className="plan-warnings">{capabilities.notes.map((note) => <li key={note}>{note}</li>)}</ul>}
        </>}
      </section>
      <section className="settings-card">
        <h2>Diagnostics</h2>
        {loading && !doctor && !error.doctor && <StatusMessage status="loading" title="Running checks…" />}
        {doctor && !error.doctor && <>
          {doctor.checks.length ? <ul className="diagnostic-list">{doctor.checks.map((check) => <li key={check.name}>
            <span className={check.ok ? 'diagnostic-ok' : 'diagnostic-warn'}>{check.ok ? 'Passed' : 'Check needed'}</span>
            <div><strong>{check.name}</strong><p className="muted">{check.detail}</p></div>
          </li>)}</ul> : <StatusMessage status="empty" title="No diagnostic checks reported" />}
          {!!doctor.warnings.length && <ul className="plan-warnings">{doctor.warnings.map((warning) => <li key={warning}>{warning}</li>)}</ul>}
        </>}
        {error.doctor && <p className="muted">Diagnostics unavailable.</p>}
      </section>
      <section className="settings-card">
        <h2>Default Guard</h2>
        <p className="muted">Planned for v0.5. Default Guard is unavailable in v0.2.</p>
      </section>
    </div>
  </>
}
