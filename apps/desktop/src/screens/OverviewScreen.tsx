import { AssociationTable } from '../components/AssociationTable'
import type { OpenPicker } from '../components/AppPicker'
import { CategoryTabs } from '../components/CategoryTabs'
import { MetricCard } from '../components/MetricCard'
import { SearchField } from '../components/SearchField'
import { groupInstalledApps } from '../lib/presentation'
import { useAppStore } from '../store/useAppStore'

export function OverviewScreen({ openPicker }: { openPicker: OpenPicker }) {
  const { associations, apps, capabilities, error, loading } = useAppStore()
  return <>
    <h1 id="page-title">File Associations</h1>
    <p className="page-description">Manage your default applications</p>
    <div className="metrics">
      <MetricCard label="File types" count={error.associations || loading || capabilities?.file_associations.read === false
        ? null : associations.filter((row) => row.key.kind !== 'Protocol').length} loading={loading} />
      <MetricCard label="Applications" count={error.apps || loading || capabilities?.discovery === false
        ? null : groupInstalledApps(apps, capabilities?.platform).length} loading={loading} />
    </div>
    <SearchField label="Search file types" />
    <CategoryTabs />
    <AssociationTable kind="Extension" openPicker={openPicker} />
  </>
}
