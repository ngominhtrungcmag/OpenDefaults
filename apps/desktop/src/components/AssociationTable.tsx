import { File, Link2 } from 'lucide-react'
import { useMemo, type KeyboardEvent } from 'react'
import { associationLabel } from '../lib/presentation'
import { useAppStore } from '../store/useAppStore'
import type { AssociationKind } from '../types/opendefaults'
import { AppPicker, type OpenPicker } from './AppPicker'
import { StatusMessage } from './StatusMessage'
import { Button } from './ui/button'

export function AssociationTable({ kind, openPicker }: { kind: Extract<AssociationKind, 'Extension' | 'Protocol'>; openPicker: OpenPicker }) {
  const { associations, capabilities, error, loading, searchQuery, categoryFilter, associationFilter, refresh } = useAppStore()
  const protocol = kind === 'Protocol'
  const label = protocol ? 'protocols' : 'file types'
  const query = searchQuery.trim().toLowerCase()
  const allRows = useMemo(() => associations.filter((row) => protocol
    ? row.key.kind === 'Protocol' : row.key.kind !== 'Protocol'), [associations, protocol])
  const nativeCounts = useMemo(() => {
    const counts = new Map<string, number>()
    for (const row of allRows) {
      if (row.native_type) counts.set(row.native_type, (counts.get(row.native_type) ?? 0) + 1)
    }
    return counts
  }, [allRows])
  // Issues: observed with less than High confidence, or the default app is no longer available.
  const matchesStatus = (row: (typeof allRows)[number]) => associationFilter === 'all'
    || (associationFilter === 'no-default' ? !row.handler : row.confidence !== 'High' || row.handler?.available === false)
  const rows = allRows.filter((row) => matchesStatus(row) && (
    protocol || categoryFilter === 'All' || row.category?.toLowerCase() === categoryFilter.toLowerCase()
  ) && (!query || [associationLabel(row.key), row.description, row.native_type, row.handler?.name, row.handler?.native_id]
    .some((text) => text?.toLowerCase().includes(query))))
  const capability = error.capabilities ? undefined
    : protocol ? capabilities?.protocol_handlers : capabilities?.file_associations
  const Icon = protocol ? Link2 : File

  // Up/Down move focus between the pickers of adjacent rows.
  function moveRow(event: KeyboardEvent<HTMLTableSectionElement>) {
    const step = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0
    const row = (event.target as HTMLElement).closest('tr')
    const target = step && (step > 0 ? row?.nextElementSibling : row?.previousElementSibling)?.querySelector<HTMLElement>('button')
    if (!target) return
    event.preventDefault()
    target.focus()
  }

  if (!allRows.length && loading) return <StatusMessage status="loading" title={`Loading ${label}…`} />
  if (error.associations) return <StatusMessage status="error" title={`Unable to load ${label}`} detail={error.associations.message}>
    <Button disabled={loading} onClick={() => void refresh()}>Retry</Button>
  </StatusMessage>
  if (capability?.read === false) return <StatusMessage status="Unsupported" title={`${protocol ? 'Protocol' : 'File type'} discovery unsupported`} detail={capability.notes} />
  if (!rows.length) return <StatusMessage status="empty" title={allRows.length ? `No matching ${label}` : `No ${label} found`}
    detail={allRows.length ? 'Try another search or filter.' : undefined} />

  return <div className="table-card">
    <table className="data-table association-table" aria-label={protocol ? 'Protocol associations' : 'File associations'} aria-busy={loading}>
      <thead><tr>
        <th scope="col">{protocol ? 'Protocol' : 'File type'}</th>
        <th scope="col" className="w-28 max-sm:!hidden">Category</th>
        <th scope="col">Default app</th>
      </tr></thead>
      <tbody onKeyDown={moveRow}>{rows.map((row) => {
        const shared = row.native_type && (nativeCounts.get(row.native_type) ?? 0) > 1
        const details = [...new Set([row.description, row.native_type].filter(Boolean))].join(' · ')
        return <tr key={JSON.stringify(row.key)}>
          <th scope="row">
            <div className="association-name">
              <span className="metric-icon" aria-hidden="true"><Icon size={16} /></span>
              <div>
                <div className="flex flex-wrap items-center gap-x-2">
                  <span className="row-name">{associationLabel(row.key)}</span>
                  {shared && <span className="caption shared-type inline-icon"><Link2 size={13} aria-hidden="true" />Shared type</span>}
                </div>
                {details && <div className="caption muted">{details}</div>}
              </div>
            </div>
          </th>
          <td className="caption muted max-sm:!hidden">{row.category ?? 'Other'}</td>
          <td><AppPicker row={row} capability={capability} platform={capabilities?.platform} open={openPicker} /></td>
        </tr>
      })}</tbody>
    </table>
  </div>
}
