import { Laptop, RefreshCw } from 'lucide-react'
import { capabilityLabels, platformLabel } from '../lib/presentation'
import { useAppStore } from '../store/useAppStore'
import { Button } from './ui/button'

export function StatusBar() {
  const { capabilities, error, lastRefreshed, loading, refresh } = useAppStore()
  const status = capabilities && !error.capabilities ? capabilities : null
  return <footer className="status-bar">
    <div className="system-summary">
      <Laptop size={16} aria-hidden="true" />
      {status ? <div>
        <span>{platformLabel(status.platform)} {status.os_version}</span>
        <span className="write-summary">
          {status.file_associations.write === status.protocol_handlers.write
            ? capabilityLabels[status.file_associations.write]
            : `Files: ${capabilityLabels[status.file_associations.write]} · Protocols: ${capabilityLabels[status.protocol_handlers.write]}`}
        </span>
      </div> : <span>{loading ? 'Detecting operating system…' : 'Operating system unavailable'}</span>}
    </div>
    <div className="refresh-summary" aria-live="polite">
      {lastRefreshed && <time dateTime={lastRefreshed} title={new Date(lastRefreshed).toLocaleString()}>
        Last refresh {new Date(lastRefreshed).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })}
      </time>}
      <Button variant="ghost" disabled={loading} onClick={() => void refresh()}>
        <RefreshCw size={14} className={loading ? 'loading-icon' : undefined} aria-hidden="true" />{loading ? 'Refreshing…' : 'Refresh'}
      </Button>
    </div>
  </footer>
}
