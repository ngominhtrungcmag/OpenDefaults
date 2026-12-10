import { AppWindow, Archive, File, History, Layers, LayoutGrid, Link2, Rocket, Settings } from 'lucide-react'
import type { Route } from '../types/opendefaults'

const groups = [
  { label: 'Workspace', items: [
    ['overview', 'Overview', LayoutGrid], ['file-types', 'File Types', File],
    ['applications', 'Applications', AppWindow], ['protocols', 'Protocols', Link2], ['setup', 'Setup', Rocket],
  ] },
  { label: 'Management', items: [
    ['profiles', 'Profiles', Layers], ['backups', 'Backups', Archive],
    ['history', 'History', History], ['settings', 'Settings', Settings],
  ] },
] as const

export const navigationLabels = Object.fromEntries(
  groups.flatMap(({ items }) => items.map(([id, name]) => [id, name] as const)),
)

export function Sidebar({ route, navigate, onNavigate }: {
  route: Route
  navigate: (route: Route) => void
  onNavigate?: () => void
}) {
  return <nav className="sidebar scrollbar-clean" aria-label="Main navigation">
    {groups.map(({ label, items }) => <div className="nav-group" role="group" aria-label={label} key={label}>
      <p className="nav-label" aria-hidden="true">{label}</p>
      {items.map(([id, name, Icon]) => <a className="nav-item" href={`#${id}`} key={id}
        aria-current={route === id ? 'page' : undefined} title={name}
        onClick={(event) => {
          if (event.metaKey || event.altKey || event.ctrlKey || event.shiftKey) return
          event.preventDefault()
          navigate(id)
          onNavigate?.()
        }}>
        <Icon size={16} aria-hidden="true" /><span>{name}</span>
      </a>)}
    </div>)}
  </nav>
}
