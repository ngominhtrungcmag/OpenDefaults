import { AssociationTable } from '../components/AssociationTable'
import type { OpenPicker } from '../components/AppPicker'
import { CategoryTabs } from '../components/CategoryTabs'
import { useAppStore } from '../store/useAppStore'
import { GroupDefaultButton } from '../components/GroupDefaultDialog'
import { SearchField } from '../components/SearchField'

export function FileTypesScreen({ openPicker }: { openPicker: OpenPicker }) {
  const category = useAppStore((s) => s.categoryFilter)
  return <>
    <h1 id="page-title">File Types</h1>
    <p className="page-description">Find and manage file associations</p>
    <div className="table-toolbar">
      <SearchField label="Search file types" />
      <CategoryTabs />
      <GroupDefaultButton category={category} />
    </div>
    <AssociationTable kind="Extension" openPicker={openPicker} />
  </>
}
