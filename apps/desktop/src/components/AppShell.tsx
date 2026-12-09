import * as Dialog from '@radix-ui/react-dialog'
import { Layers, Menu, Settings, X } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import type { ReactNode, Ref } from 'react'
import type { Route } from '../types/opendefaults'
import { navigationLabels, Sidebar } from './Sidebar'
import { StatusBar } from './StatusBar'
import { Button } from './ui/button'

export function AppShell({ children, route, navigate, mainRef }: {
  children: ReactNode
  route: Route
  navigate: (route: Route) => void
  mainRef: Ref<HTMLElement>
}) {
  const [navigationOpen, setNavigationOpen] = useState(false)
  const drawerRoute = useRef(route)

  useEffect(() => {
    if (!navigationOpen) return
    const desktop = window.matchMedia('(min-width: 1024px)')
    const closeOnDesktop = () => { if (desktop.matches) setNavigationOpen(false) }
    desktop.addEventListener('change', closeOnDesktop)
    return () => desktop.removeEventListener('change', closeOnDesktop)
  }, [navigationOpen])

  return <div className="app-frame">
    <aside className="desktop-sidebar">
      <div className="brand-row"><Layers size={20} aria-hidden="true" />OpenDefaults</div>
      <Sidebar route={route} navigate={navigate} />
    </aside>
    <header className="app-header">
      <div className="mobile-brand">
        <Dialog.Root open={navigationOpen} onOpenChange={(open) => {
          if (open) drawerRoute.current = route
          setNavigationOpen(open)
        }}>
          <Dialog.Trigger asChild>
            <Button variant="ghost" className="icon-button" aria-label="Open navigation"><Menu size={20} aria-hidden="true" /></Button>
          </Dialog.Trigger>
          <Dialog.Portal>
            <Dialog.Overlay className="dialog-overlay" />
            <Dialog.Content className="navigation-drawer" aria-describedby={undefined}
              onCloseAutoFocus={(event) => {
                if (drawerRoute.current !== route) event.preventDefault()
              }}>
              <div className="brand-row">
                <Layers size={20} aria-hidden="true" />
                <Dialog.Title className="sr-only">Main navigation</Dialog.Title>
                <span>OpenDefaults</span>
                <Dialog.Close asChild>
                  <Button variant="ghost" className="icon-button" aria-label="Close navigation"><X size={20} aria-hidden="true" /></Button>
                </Dialog.Close>
              </div>
              <Sidebar route={route} navigate={navigate} onNavigate={() => setNavigationOpen(false)} />
            </Dialog.Content>
          </Dialog.Portal>
        </Dialog.Root>
        <Layers size={20} aria-hidden="true" />OpenDefaults
      </div>
      <span className="header-context">{navigationLabels[route]}</span>
      <Button variant="ghost" className="icon-button" aria-label="Open Settings" onClick={() => navigate('settings')}>
        <Settings size={20} aria-hidden="true" />
      </Button>
    </header>
    <main className="main-pane scrollbar-clean" ref={mainRef} tabIndex={-1} aria-labelledby="page-title">{children}</main>
    <StatusBar />
  </div>
}
