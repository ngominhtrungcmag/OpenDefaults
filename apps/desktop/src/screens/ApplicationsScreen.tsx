import { AppWindow } from 'lucide-react'
import { SearchField } from '../components/SearchField'
import { StatusMessage } from '../components/StatusMessage'
import { Button } from '../components/ui/button'
import { groupInstalledApps, normalizedAppId } from '../lib/presentation'
import { useAppStore } from '../store/useAppStore'

export function ApplicationsScreen() {
  const { apps, associations, capabilities, loading, error, searchQuery, refresh } = useAppStore()
  const query = searchQuery.trim().toLowerCase()
  const platform = capabilities?.platform
  const installed = groupInstalledApps(apps, platform)
  const rows = installed.filter((app) => !query || [app.name, app.portable_alias, ...app.native_ids, ...app.supported_types]
    .some((value) => value?.toLowerCase().includes(query)))
  const counts = new Map<string, number>()
  for (const { handler } of associations) {
    if (handler) {
      const id = normalizedAppId(handler.native_id, platform)
      counts.set(id, (counts.get(id) ?? 0) + 1)
    }
  }
  return <>
    <h1 id="page-title">Applications</h1>
    <div className="table-toolbar"><SearchField label="Search applications" /></div>
    {loading && !installed.length ? <StatusMessage status="loading" title="Loading applications…" />
      : error.apps ? <StatusMessage status="error" title="Unable to load applications" detail={error.apps.message}>
        <Button disabled={loading} onClick={() => void refresh()}>Retry</Button>
      </StatusMessage> : capabilities?.discovery === false ? <StatusMessage status="Unsupported" title="Application discovery unsupported" />
      : !rows.length ? <StatusMessage status="empty" title={installed.length ? 'No matching applications' : 'No installed apps found'} />
      : <>
        {error.associations && <StatusMessage status="error" title="Default assignment counts unavailable" detail={error.associations.message}>
          <Button disabled={loading} onClick={() => void refresh()}>Retry</Button>
        </StatusMessage>}
        <div className="table-card">
          <table className="data-table applications-table" aria-label="Installed applications" aria-busy={loading}>
            <thead><tr><th scope="col">Application</th><th scope="col">Defaults</th><th scope="col">Supported types</th></tr></thead>
            <tbody>{rows.map((app) => <tr key={app.native_id}>
              <th scope="row">
                <div className="association-name">
                  <span className="metric-icon" aria-hidden="true"><AppWindow size={16} /></span>
                  <div>
                    <div className="row-name">{app.name}</div>
                    <div className="caption muted">{app.native_ids.join(', ')}</div>
                    <div className="caption muted">{app.version ? `Version ${app.version}` : 'Version unavailable'}</div>
                  </div>
                </div>
              </th>
              <td><span className="badge">{error.associations ? 'Unavailable' : app.native_ids.reduce(
                (total, id) => total + (counts.get(normalizedAppId(id, platform)) ?? 0), 0)}</span></td>
              <td>{app.supported_types.length ? <details>
                <summary>{app.supported_types.length} {app.supported_types.length === 1 ? 'type' : 'types'}</summary>
                <div className="caption muted">{app.supported_types.join(', ')}</div>
              </details> : <span className="muted">None reported</span>}</td>
            </tr>)}</tbody>
          </table>
        </div>
      </>}
  </>
}
