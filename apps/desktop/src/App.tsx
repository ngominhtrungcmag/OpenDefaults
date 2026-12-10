import * as Dialog from '@radix-ui/react-dialog'
import { useEffect, useRef, useState } from 'react'
import { AppPickerDialog, type OpenPicker } from './components/AppPicker'
import { AppShell } from './components/AppShell'
import { GuardBanner } from './components/GuardBanner'
import { StatusMessage } from './components/StatusMessage'
import { Button } from './components/ui/button'
import { DialogContent } from './components/ui/dialog'
import { associationLabel, sameAssociationKey } from './lib/presentation'
import { ApplicationsScreen } from './screens/ApplicationsScreen'
import { FileTypesScreen } from './screens/FileTypesScreen'
import { OverviewScreen } from './screens/OverviewScreen'
import { PlaceholderScreen } from './screens/PlaceholderScreen'
import { BackupsScreen } from './screens/BackupsScreen'
import { ProfilesScreen } from './screens/ProfilesScreen'
import { ProtocolsScreen } from './screens/ProtocolsScreen'
import { SetupScreen } from './screens/SetupScreen'
import { SettingsScreen } from './screens/SettingsScreen'
import { useAppStore } from './store/useAppStore'
import { applyTheme, colorScheme, useThemeStore } from './store/useThemeStore'
import type { PickerRequest, Route } from './types/opendefaults'

const routes: Route[] = ['overview', 'file-types', 'applications', 'protocols', 'profiles', 'backups', 'history', 'settings', 'setup']

export default function App() {
  const {
    route, navigate, refresh, applying, verifying, changeError, changeResult, pendingChange,
    closeChange, resumeChange, dismissPendingChange, verify,
  } = useAppStore()
  const [picker, setPicker] = useState<PickerRequest | null>(null)
  const main = useRef<HTMLElement>(null)
  const trigger = useRef<HTMLButtonElement>(null)
  const initialRoute = useRef(route)

  useEffect(() => {
    void refresh()
    const media = window.matchMedia(colorScheme)
    const syncTheme = () => applyTheme(useThemeStore.getState().theme)
    syncTheme()
    media.addEventListener('change', syncTheme)
    return () => media.removeEventListener('change', syncTheme)
  }, [refresh])

  useEffect(() => {
    const syncRoute = () => {
      const hash = routes.find((candidate) => `#${candidate}` === window.location.hash)
      navigate(hash ?? 'overview')
    }
    syncRoute()
    window.addEventListener('hashchange', syncRoute)
    return () => window.removeEventListener('hashchange', syncRoute)
  }, [navigate])

  useEffect(() => {
    if (initialRoute.current === route) return
    initialRoute.current = route
    main.current?.scrollTo?.(0, 0)
    main.current?.focus()
  }, [route])

  const goTo = (route: Route) => {
    if (window.location.hash !== `#${route}`) window.location.hash = route
    navigate(route)
  }
  const openPicker: OpenPicker = (request, button) => {
    if (applying || verifying) return
    if (pendingChange && sameAssociationKey(request.row.key, pendingChange.request.row.key)) resumeChange()
    else dismissPendingChange()
    trigger.current = button
    setPicker(request)
  }
  const closePicker = () => {
    if (!picker || applying || verifying) return
    closeChange(picker)
    setPicker(null)
  }
  const screens = {
    overview: <OverviewScreen openPicker={openPicker} />,
    'file-types': <FileTypesScreen openPicker={openPicker} />,
    applications: <ApplicationsScreen />,
    protocols: <ProtocolsScreen openPicker={openPicker} />,
    profiles: <ProfilesScreen />,
    backups: <BackupsScreen />,
    history: <PlaceholderScreen name="History" version="v0.5" />,
    settings: <SettingsScreen />,
    setup: <SetupScreen />,
  }
  return <>
    <AppShell route={route} navigate={goTo} mainRef={main}>
      <GuardBanner />
      {pendingChange && <StatusMessage
        status={verifying ? 'loading' : changeError ? 'error' : pendingChange.changeResult.outcome}
        title={verifying ? 'Verifying default…' : changeError ? 'Unable to verify the default' : undefined}
        detail={`${pendingChange.app.name} for ${associationLabel(pendingChange.request.row.key)}. ${changeError?.message
          ?? pendingChange.changeResult.error ?? 'Verify to check the current default.'}`}>
        <div className="pending-actions">
          <Button variant="primary" disabled={verifying} onClick={async () => {
            await verify()
            if (!useAppStore.getState().pendingChange) main.current?.focus()
          }}>Verify</Button>
          <Button disabled={verifying} aria-haspopup="dialog"
            onClick={(event) => openPicker(pendingChange.request, event.currentTarget)}>Resume</Button>
          <Button disabled={verifying} onClick={() => {
            dismissPendingChange()
            main.current?.focus()
          }}>Dismiss</Button>
        </div>
      </StatusMessage>}
      <div role="status" className="sr-only">{!picker && changeResult?.outcome === 'Verified' ? 'Default verified.' : ''}</div>
      {screens[route]}
    </AppShell>
    <Dialog.Root open={!!picker} onOpenChange={(open) => { if (!open) closePicker() }}>
      <DialogContent onCloseAutoFocus={(event) => {
        event.preventDefault()
        if (trigger.current?.isConnected) trigger.current.focus()
        else main.current?.focus()
      }} onPointerDownOutside={(event) => event.preventDefault()}>
        {picker && <AppPickerDialog request={picker} initialApp={pendingChange?.app} />}
      </DialogContent>
    </Dialog.Root>
  </>
}
