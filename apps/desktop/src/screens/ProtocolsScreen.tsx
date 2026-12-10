import { AssociationTable } from '../components/AssociationTable'
import type { OpenPicker } from '../components/AppPicker'
import { AssociationFilterTabs } from '../components/CategoryTabs'
import { SearchField } from '../components/SearchField'

export function ProtocolsScreen({ openPicker }: { openPicker: OpenPicker }) {
  return <>
    <h1 id="page-title">Protocols</h1>
    <p className="page-description">Manage handlers for links and URL schemes</p>
    <div className="table-toolbar"><SearchField label="Search protocols" /><AssociationFilterTabs /></div>
    <AssociationTable kind="Protocol" openPicker={openPicker} />
  </>
}
