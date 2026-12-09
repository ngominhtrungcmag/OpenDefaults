import { AppWindow, FileCode2, GitBranch } from 'lucide-react'
import { AssociationTable } from '../components/AssociationTable'
import type { OpenPicker } from '../components/AppPicker'
import { CategoryTabs } from '../components/CategoryTabs'
import { MetricCard } from '../components/MetricCard'
import { SearchField } from '../components/SearchField'
import { groupInstalledApps } from '../lib/presentation'
import { useAppStore } from '../store/useAppStore'

export function OverviewScreen({ openPicker }: { openPicker: OpenPicker }) {
  const { associations, apps, capabilities, error, loading } = useAppStore()
  const fileTypes = error.associations || loading || capabilities?.file_associations.read === false
    ? null : associations.filter((row) => row.key.kind !== 'Protocol')
  const nativeCounts = new Map<string, number>()
  for (const row of fileTypes ?? []) {
    if (row.native_type) nativeCounts.set(row.native_type, (nativeCounts.get(row.native_type) ?? 0) + 1)
  }
  const sharedTypes = fileTypes ? [...nativeCounts.values()].filter((count) => count > 1).length : null
  return <>
    <h1 id="page-title">File Associations</h1>
    <p className="page-description">Manage your default applications</p>
    <div className="metrics">
      <MetricCard label="File types" count={fileTypes?.length ?? null} loading={loading} icon={<FileCode2 size={16} />} />
      <MetricCard label="Applications" count={error.apps || loading || capabilities?.discovery === false
        ? null : groupInstalledApps(apps, capabilities?.platform).length} loading={loading} icon={<AppWindow size={16} />} />
      <MetricCard label="Shared types" count={sharedTypes} loading={loading} icon={<GitBranch size={16} />} />
    </div>
    <div className="table-toolbar">
      <SearchField label="Search file types" />
      <CategoryTabs />
    </div>
    <AssociationTable kind="Extension" openPicker={openPicker} />
  </>
}
