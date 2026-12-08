import { Layers, Settings } from 'lucide-react'
import type { ReactNode, Ref } from 'react'
import type { Route } from '../types/opendefaults'
import { Sidebar } from './Sidebar'
import { StatusBar } from './StatusBar'
import { Button } from './ui/button'

export function AppShell({ children, route, navigate, mainRef }: {
  children: ReactNode
  route: Route
  navigate: (route: Route) => void
  mainRef: Ref<HTMLElement>
}) {
  return <div className="app-frame">
    <header className="app-header">
      <div className="brand"><Layers size={26} aria-hidden="true" />OpenDefaults</div>
      <Button variant="ghost" className="icon-button" aria-label="Open Settings" onClick={() => navigate('settings')}>
        <Settings size={20} aria-hidden="true" />
      </Button>
    </header>
    <div className="app-body">
      <Sidebar route={route} navigate={navigate} />
      <main className="main-pane" ref={mainRef} tabIndex={-1} aria-labelledby="page-title">{children}</main>
    </div>
    <StatusBar />
  </div>
}
