import '@testing-library/jest-dom/vitest'
import { act, cleanup, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import App from './App'
import { StatusMessage } from './components/StatusMessage'
import { useAppStore } from './store/useAppStore'
import { useThemeStore } from './store/useThemeStore'
import type {
  ApplicationRef, ChangeOutcome, ObservedAssociation, PlatformCapabilities, PreparedPlan,
} from './types/opendefaults'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const events = vi.hoisted(() => ({ handlers: {} as Record<string, (e: { payload: unknown }) => void> }))
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (name: string, cb: (e: { payload: unknown }) => void) => { events.handlers[name] = cb; return () => {} }),
}))
const pickFile = vi.hoisted(() => vi.fn())
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: pickFile }))
const ipc = vi.mocked(invoke)
const native = { __TAURI_INTERNALS__: {} }
const preview: ApplicationRef = {
  native_id: 'com.example.Preview', name: 'Preview', available: true,
  portable_alias: null, executable_path: null, version: '2.0', supported_types: ['public.jpeg'],
}
const editor: ApplicationRef = { ...preview, native_id: 'com.example.Editor', name: 'Editor' }
const jpg: ObservedAssociation = {
  key: { kind: 'Extension', value: 'jpg', role: null },
  category: 'Media', description: 'JPEG image', native_type: 'public.jpeg', handler: preview,
  source: 'OS', observed_at: '2026-12-08T01:00:00Z', confidence: 'High',
}
const jpeg = { ...jpg, key: { ...jpg.key, value: 'jpeg' } }
const json: ObservedAssociation = {
  ...jpg, key: { ...jpg.key, value: 'json' }, category: 'Code',
  description: 'JSON document', native_type: 'public.json', handler: editor,
}
const protocol: ObservedAssociation = {
  ...jpg, key: { kind: 'Protocol', value: 'https', role: null }, category: 'Protocols',
  description: 'HTTPS URL', native_type: 'https', handler: editor,
}
const windows = { read: true, write: 'GuidedWrite', notes: null } as const
const mac = { read: true, write: 'DirectWrite', notes: null } as const
const systemTheme = new EventTarget()
let dark = false

function mockPlatform({
  guided = false, platform = guided ? 'Windows' : 'MacOs', associations = [jpg, jpeg, json, protocol], outcome,
  unavailable = false, apps = [preview, editor], compatible = [...apps, { ...editor, native_id: 'missing', name: 'Missing', available: false }],
  planError, settingsError,
}: {
  guided?: boolean; platform?: PlatformCapabilities['platform']; associations?: ObservedAssociation[]
  outcome?: ChangeOutcome; unavailable?: boolean; apps?: ApplicationRef[]; compatible?: ApplicationRef[]
  planError?: string; settingsError?: string
} = {}) {
  const capability = guided ? windows : mac
  const capabilities: PlatformCapabilities = {
    platform, os_version: '27.3', discovery: true,
    file_associations: capability, protocol_handlers: capability, notes: [],
  }
  let updated = false
  const updatedJpg = { ...jpg, handler: editor }
  const plan: PreparedPlan = {
    plan_id: 'backend-issued-id',
    plan: {
      key: jpg.key, desired_handler: editor, observed_before: jpg, capability,
      native_affected_keys: ['jpg', 'jpeg', 'public.jpeg'], warnings: ['A shared native type is affected.'],
    },
  }
  ipc.mockImplementation(async (command) => {
    switch (command) {
      case 'get_capabilities': return capabilities
      case 'list_apps': return apps
      case 'list_associations':
        if (unavailable) throw { code: 'platform_error', message: 'Discovery failed.' }
        return updated
          ? associations.map((row) => row.native_type === jpg.native_type ? { ...row, handler: editor } : row)
          : [...associations]
      case 'get_doctor':
        return { ...capabilities, capabilities, checks: [{ name: 'Discovery', ok: true, detail: 'OS responded' }], warnings: [] }
      case 'compatible_apps': return compatible
      case 'plan_change':
        if (planError) throw { code: 'platform_error', message: planError }
        return plan
      case 'open_system_settings':
        if (settingsError) throw { code: 'platform_error', message: settingsError }
        return { outcome: 'PendingUser', observed_after: null, error: null }
      case 'apply_change':
        updated = !guided && (!outcome || outcome === 'Verified')
        return { outcome: outcome ?? (guided ? 'PendingUser' : 'Verified'), observed_after: updated ? updatedJpg : null, error: null }
      case 'verify_change':
        updated = true
        return { outcome: 'Verified', observed_after: updatedJpg, error: null }
      default: throw new Error(`Unexpected IPC command ${command}`)
    }
  })
  return { observeChange: () => { updated = true } }
}

beforeEach(() => {
  vi.stubGlobal('__TAURI_INTERNALS__', native.__TAURI_INTERNALS__)
  vi.stubGlobal('matchMedia', () => ({
    matches: dark,
    addEventListener: systemTheme.addEventListener.bind(systemTheme),
    removeEventListener: systemTheme.removeEventListener.bind(systemTheme),
  }))
  dark = false
  const storage = new Map<string, string>()
  vi.stubGlobal('localStorage', {
    getItem: (key: string) => storage.get(key) ?? null,
    setItem: (key: string, value: string) => storage.set(key, value),
  })
  history.replaceState(null, '', '/')
  useAppStore.setState(useAppStore.getInitialState(), true)
  useThemeStore.setState(useThemeStore.getInitialState(), true)
  ipc.mockReset()
})

afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})

describe('discovery', () => {
  it('counts native Linux content types and lets the user search and open them from File Types', async () => {
    const webp: ObservedAssociation = {
      ...jpg, key: { kind: 'ContentType', value: 'image/webp', role: null },
      description: 'WebP image', native_type: 'image/webp',
    }
    mockPlatform({ platform: 'Linux', associations: [jpg, webp, protocol] })
    const user = userEvent.setup()
    render(<App />)
    const metric = await screen.findByText('File types', { selector: '.metric-card span' })
    await waitFor(() => expect(metric.parentElement).toHaveTextContent('2'))
    await user.click(screen.getByRole('link', { name: 'File Types' }))
    await user.type(screen.getByRole('searchbox'), 'image/webp')
    expect(screen.queryByText('.jpg')).not.toBeInTheDocument()
    expect(screen.queryByText('https:')).not.toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Default app for image/webp: Preview' }))
    expect(await screen.findByRole('dialog', { name: 'Choose an app for image/webp' })).toBeInTheDocument()
    expect(ipc).toHaveBeenCalledWith('compatible_apps', { key: webp.key })
  })

  it('counts related Windows ProgIDs once and combines their assignments and supported types', async () => {
    const pdf = { ...preview, native_id: 'MSEdgePDF', name: 'Microsoft Edge', executable_path: ' C:\\Edge\\msedge.exe ', supported_types: ['.pdf'] }
    const html = { ...pdf, native_id: 'MSEdgeHTM', executable_path: 'c:\\edge\\MSEDGE.EXE', supported_types: ['.pdf', '.html'] }
    mockPlatform({ guided: true, apps: [pdf, html], associations: [
      { ...jpg, handler: { ...pdf, native_id: 'msedgepdf' } }, { ...protocol, handler: html },
    ] })
    const user = userEvent.setup()
    render(<App />)
    const metric = await screen.findByText('Applications', { selector: '.metric-card span' })
    await waitFor(() => expect(metric.parentElement).toHaveTextContent('1'))
    await user.click(screen.getByRole('link', { name: 'Applications' }))
    const table = screen.getByRole('table', { name: 'Installed applications' })
    expect(within(table).getAllByRole('row')).toHaveLength(2)
    await user.type(screen.getByRole('searchbox'), 'msedgehtm')
    const row = within(table).getByRole('row', { name: /Microsoft Edge/ })
    expect(within(row).getByRole('cell', { name: '2' })).toBeInTheDocument()
    await user.click(within(row).getByText('2 types'))
    expect(within(row).getByText('.pdf, .html')).toBeVisible()
  })

  it('shows observed counts, shared types and only the rows matching both filters', async () => {
    mockPlatform()
    const user = userEvent.setup()
    render(<App />)
    expect(await screen.findByText('.jpg')).toBeInTheDocument()
    expect(screen.getByText('3', { selector: 'strong' })).toBeInTheDocument()
    expect(screen.getByText('2', { selector: 'strong' })).toBeInTheDocument()
    expect(screen.getAllByText('Shared type')).toHaveLength(2)
    expect(screen.queryByText('https:')).not.toBeInTheDocument()
    const search = screen.getByRole('searchbox')
    await user.type(search, '.jpg')
    expect(screen.queryByText('.jpeg')).not.toBeInTheDocument()
    await user.click(screen.getByRole('tab', { name: 'Code' }))
    expect(screen.getByText('No matching file types')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Clear search' }))
    expect(search).toHaveFocus()
    expect(screen.getByText('.json')).toBeInTheDocument()
    expect(screen.queryByText('.jpg')).not.toBeInTheDocument()
    await user.click(screen.getByRole('link', { name: 'Applications' }))
    expect(screen.getByText('com.example.Preview')).toBeInTheDocument()
    const appRow = screen.getByRole('row', { name: /com.example.Preview/ })
    await user.click(within(appRow).getByText('1 type'))
    expect(within(appRow).getByText('public.jpeg')).toBeVisible()
    await user.click(screen.getByRole('link', { name: 'Protocols' }))
    expect(screen.getByText('https:')).toBeInTheDocument()
  })

  it('shows loading before reporting a genuinely empty list', async () => {
    mockPlatform({ associations: [] })
    render(<App />)
    expect(screen.getByText('Loading file types…')).toBeInTheDocument()
    expect(await screen.findByText('No file types found')).toBeInTheDocument()
    const fileTypesMetric = screen.getByText('File types').closest('.metric-card')
    expect(fileTypesMetric?.querySelector('strong')).toHaveTextContent(/^0$/)
  })

  it('lets the user retry a failed discovery command', async () => {
    mockPlatform({ unavailable: true })
    const user = userEvent.setup()
    render(<App />)
    expect(await screen.findByRole('alert')).toHaveTextContent('Discovery failed.')
    mockPlatform()
    await user.click(screen.getByRole('button', { name: 'Retry' }))
    expect(await screen.findByText('.jpg')).toBeInTheDocument()
  })

  it('reports unavailable in a browser and never invokes IPC', async () => {
    vi.stubGlobal('__TAURI_INTERNALS__', undefined)
    render(<App />)
    expect(await screen.findByRole('alert')).toHaveTextContent('Open the OpenDefaults desktop app')
    expect(screen.getByRole('button', { name: 'Retry' })).toBeEnabled()
    expect(ipc).not.toHaveBeenCalled()
  })
})

async function prepare(user: ReturnType<typeof userEvent.setup>, guided = false) {
  const picker = await screen.findByRole('button', { name: guided
    ? 'Change .jpg in Windows Settings…'
    : 'Default app for .jpg: Preview' })
  await user.click(picker)
  const dialog = screen.getByRole('dialog')
  const candidate = await within(dialog).findByRole('button', { name: /Editor/ })
  expect(within(dialog).getByText('Current default: Preview')).toBeInTheDocument()
  expect(within(dialog).queryByRole('button', { name: /Preview/ })).not.toBeInTheDocument()
  expect(within(dialog).queryByText('Missing')).not.toBeInTheDocument()
  await user.click(candidate)
  await within(dialog).findByText('public.jpeg', { selector: 'li' })
  return dialog
}

describe('change plans', () => {
  it('opens Windows Settings without a target app and refreshes the observed default', async () => {
    const { observeChange } = mockPlatform({ guided: true, compatible: [preview] })
    const user = userEvent.setup()
    render(<App />)
    await user.click(await screen.findByRole('button', { name: 'Change .jpg in Windows Settings…' }))
    const dialog = screen.getByRole('dialog')
    expect(await within(dialog).findByText('No other compatible apps found')).toBeInTheDocument()
    await user.click(within(dialog).getByRole('button', { name: 'Open Windows Settings' }))
    expect(await within(dialog).findByText('Pending user action')).toBeInTheDocument()
    expect(ipc).toHaveBeenCalledWith('open_system_settings', { key: jpg.key })
    observeChange()
    await user.click(within(dialog).getByRole('button', { name: 'Refresh' }))
    expect(await within(dialog).findByText('Current default: Editor')).toBeInTheDocument()
    expect(ipc.mock.calls.some(([command]) => command === 'verify_change')).toBe(false)
  })

  it('shows an error and a refresh action if direct Windows Settings launch fails', async () => {
    mockPlatform({ guided: true, compatible: [], settingsError: 'Windows Settings could not open.' })
    const user = userEvent.setup()
    render(<App />)
    await user.click(await screen.findByRole('button', { name: 'Change .jpg in Windows Settings…' }))
    const dialog = screen.getByRole('dialog')
    await user.click(await within(dialog).findByRole('button', { name: 'Open Windows Settings' }))
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('Windows Settings could not open.')
    expect(within(dialog).getByRole('button', { name: 'Refresh' })).toBeEnabled()
  })

  it('previews an available compatible app outside the global inventory from File Types', async () => {
    const missing = { ...editor, native_id: 'missing', name: 'Missing', available: false }
    mockPlatform({ apps: [preview], compatible: [preview, editor, missing] })
    const user = userEvent.setup()
    render(<App />)
    await user.click(screen.getByRole('link', { name: 'File Types' }))
    expect(screen.getByRole('heading', { name: 'File Types' })).toBeVisible()
    const dialog = await prepare(user)
    expect(within(dialog).getByText('Editor', { selector: 'dd' })).toBeVisible()
    expect(ipc).toHaveBeenCalledWith('plan_change', { key: jpg.key, appQuery: editor.native_id })
    await user.keyboard('{Escape}')
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Default app for .jpg: Preview' })).toHaveFocus()
    expect(ipc.mock.calls.some(([command]) => command === 'apply_change')).toBe(false)
  })

  it('lets the user recover if planning a compatible app fails', async () => {
    mockPlatform({ platform: 'Linux', planError: 'App is no longer installed.' })
    const user = userEvent.setup()
    render(<App />)
    await user.click(await screen.findByRole('button', { name: 'Default app for .jpg: Preview' }))
    const dialog = screen.getByRole('dialog')
    const candidate = await within(dialog).findByRole('button', { name: /Editor/ })
    await user.click(candidate)
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('App is no longer installed.')
    expect(within(dialog).getByRole('button', { name: 'Retry' })).toBeEnabled()
    await user.click(within(dialog).getByRole('button', { name: 'Choose another app' }))
    expect(within(dialog).getByRole('heading', { name: 'Choose an app for .jpg' })).toBeInTheDocument()
    expect(within(dialog).getByRole('button', { name: /Editor/ })).toBeEnabled()
  })

  it.each(['Verify', 'Resume', 'Reopen', 'Dismiss', 'New key'])('keeps a closed pending plan reachable via %s', async (action) => {
    const requested = action === 'Resume'
    const { observeChange } = mockPlatform({ guided: true, outcome: requested ? 'Requested' : 'PendingUser' })
    const user = userEvent.setup()
    render(<App />)
    const dialog = await prepare(user, true)
    await user.click(within(dialog).getByRole('button', { name: 'Open Windows Settings' }))
    const status = requested ? 'Change requested' : 'Pending user action'
    await within(dialog).findByText(status)
    await user.keyboard('{Escape}')
    const main = screen.getByRole('main')
    expect(within(main).getByText(status)).toBeInTheDocument()
    if (action === 'Dismiss' || action === 'New key') {
      await user.click(action === 'Dismiss' ? within(main).getByRole('button', { name: 'Dismiss' })
        : within(main).getByRole('button', { name: 'Change .jpeg in Windows Settings…' }))
      expect(useAppStore.getState().pendingChange).toBeNull()
      return
    }
    observeChange()
    await user.click(screen.getByRole('button', { name: 'Refresh' }))
    await waitFor(() => expect(screen.getAllByText('Current: Editor')).toHaveLength(3))
    if (action !== 'Verify') {
      await user.click(action === 'Resume' ? within(main).getByRole('button', { name: 'Resume' })
        : within(main).getByRole('button', { name: 'Change .jpg in Windows Settings…' }))
      expect(screen.getByRole('dialog', { name: 'Review change for .jpg' })).toBeInTheDocument()
    }
    await user.click(screen.getByRole('button', { name: 'Verify' }))
    await waitFor(() => expect(useAppStore.getState().pendingChange).toBeNull())
    expect(ipc).toHaveBeenCalledWith('verify_change', { key: jpg.key, expected: editor })
    expect(ipc.mock.calls.filter(([command]) => command === 'plan_change')).toHaveLength(1)
  })

  it('previews native impact, then applies the exact backend-issued plan ID', async () => {
    mockPlatform()
    const user = userEvent.setup()
    render(<App />)
    const dialog = await prepare(user)
    expect(dialog).toHaveTextContent('A shared native type is affected.')
    expect(within(dialog).getByText('jpeg', { selector: 'li' })).toBeInTheDocument()
    expect(ipc).toHaveBeenCalledWith('plan_change', { key: jpg.key, appQuery: editor.native_id })
    expect(ipc.mock.calls.some(([command]) => command === 'apply_change')).toBe(false)
    await user.click(within(dialog).getByRole('button', { name: 'Confirm' }))
    expect(await within(dialog).findByText('Verified')).toBeInTheDocument()
    expect(ipc).toHaveBeenCalledWith('apply_change', { planId: 'backend-issued-id' })
    await user.click(within(dialog).getByRole('button', { name: 'Close' }))
    expect(await screen.findByRole('button', { name: 'Default app for .jpg: Editor' })).toHaveFocus()
  })

  it.each(['Verify', 'Resume'])('verifies the original direct-write scope after closing via %s', async (action) => {
    const associations = [jpg]
    mockPlatform({ associations, outcome: 'Requested' })
    const user = userEvent.setup()
    render(<App />)
    const dialog = await prepare(user)
    await user.click(within(dialog).getByRole('button', { name: 'Confirm' }))
    await within(dialog).findByText('Change requested')
    await user.keyboard('{Escape}')

    associations[0] = { ...jpg, native_type: 'public.image' }
    await user.click(screen.getByRole('button', { name: 'Refresh' }))
    await screen.findByText(/JPEG image · public\.image/)

    if (action === 'Resume') {
      await user.click(screen.getByRole('button', { name: 'Resume' }))
      expect(screen.getByRole('dialog', { name: 'Review change for .jpg' })).toBeInTheDocument()
    }
    await user.click(screen.getByRole('button', { name: 'Verify' }))
    await waitFor(() => expect(useAppStore.getState().pendingChange).toBeNull())
    expect(ipc).toHaveBeenCalledWith('verify_change', {
      key: jpg.key, expected: editor, expectedNativeType: 'public.jpeg',
    })
    expect(ipc.mock.calls.filter(([command]) => command === 'plan_change')).toHaveLength(1)
  })

  it('opens the Windows guided flow and verifies only when asked', async () => {
    mockPlatform({ guided: true, compatible: [preview, { ...editor, native_id: editor.native_id.toLowerCase() }] })
    const user = userEvent.setup()
    render(<App />)
    const dialog = await prepare(user, true)
    await user.click(within(dialog).getByRole('button', { name: 'Open Windows Settings' }))
    expect(await within(dialog).findByText('Pending user action')).toBeInTheDocument()
    expect(ipc.mock.calls.some(([command]) => command === 'verify_change')).toBe(false)
    await user.click(within(dialog).getByRole('button', { name: 'Verify' }))
    expect(await within(dialog).findByText('Verified')).toBeInTheDocument()
    expect(ipc).toHaveBeenCalledWith('verify_change', { key: jpg.key, expected: editor })
  })

  it('prepares a fresh plan after a conflict and requires a second confirmation', async () => {
    mockPlatform({ outcome: 'Conflict' })
    const user = userEvent.setup()
    render(<App />)
    const dialog = await prepare(user)
    await user.click(within(dialog).getByRole('button', { name: 'Confirm' }))
    expect(await within(dialog).findByText('Conflict')).toBeInTheDocument()
    await user.click(within(dialog).getByRole('button', { name: 'Retry' }))
    expect(await within(dialog).findByRole('button', { name: 'Confirm' })).toBeInTheDocument()
    expect(ipc.mock.calls.filter(([command]) => command === 'plan_change')).toHaveLength(2)
    expect(ipc.mock.calls.filter(([command]) => command === 'apply_change')).toHaveLength(1)
  })

  it.each([
    ['Requested', 'Change requested'], ['PendingUser', 'Pending user action'], ['Verified', 'Verified'],
    ['Failed', 'Change failed'], ['Unsupported', 'Unsupported'], ['Conflict', 'Conflict'], ['Unknown', 'Unknown result'],
  ] as const)('labels the %s outcome', (outcome, label) => {
    render(<StatusMessage status={outcome} detail="OS detail" />)
    expect(screen.getByText(label)).toBeInTheDocument()
    expect(screen.getByText('OS detail')).toBeInTheDocument()
  })
})

it('supports keyboard activation and restores focus after Escape cancels a plan', async () => {
  mockPlatform()
  const user = userEvent.setup()
  render(<App />)
  const trigger = await screen.findByRole('button', { name: 'Default app for .jpg: Preview' })
  screen.getByRole('tab', { name: 'Archives' }).focus()
  await user.tab()
  expect(trigger).toHaveFocus()
  await user.keyboard('{Enter}')
  const dialog = screen.getByRole('dialog')
  const candidate = await within(dialog).findByRole('button', { name: /Editor/ })
  await user.tab({ shift: true })
  expect(candidate).toHaveFocus()
  await user.keyboard('{Enter}')
  expect(await within(dialog).findByRole('button', { name: 'Confirm' })).toBeInTheDocument()
  await user.keyboard('{Escape}')
  await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument())
  expect(trigger).toHaveFocus()
  expect(ipc.mock.calls.some(([command]) => command === 'apply_change')).toBe(false)
})

it('persists appearance, follows system changes and identifies unshipped features', async () => {
  mockPlatform()
  const user = userEvent.setup()
  render(<App />)
  await screen.findByText('.jpg')
  await user.click(screen.getByRole('button', { name: 'Open Settings' }))
  const appearance = within(screen.getByRole('radiogroup', { name: 'Appearance' }))
  const systemOption = appearance.getByRole('radio', { name: 'System' })
  const darkOption = appearance.getByRole('radio', { name: 'Dark' })
  const lightOption = appearance.getByRole('radio', { name: 'Light' })
  expect(systemOption).toHaveAttribute('aria-checked', 'true')
  await user.click(darkOption)
  expect(darkOption).toHaveAttribute('aria-checked', 'true')
  expect(systemOption).toHaveAttribute('aria-checked', 'false')
  expect(document.documentElement).toHaveAttribute('data-theme', 'dark')
  expect(localStorage.getItem('opendefaults-theme')).toBe('dark')
  await user.click(lightOption)
  expect(lightOption).toHaveAttribute('aria-checked', 'true')
  expect(document.documentElement).toHaveAttribute('data-theme', 'light')
  dark = true
  await user.click(systemOption)
  expect(systemOption).toHaveAttribute('aria-checked', 'true')
  expect(document.documentElement).toHaveAttribute('data-theme', 'dark')
  dark = false
  systemTheme.dispatchEvent(new Event('change'))
  expect(document.documentElement).toHaveAttribute('data-theme', 'light')
  expect(screen.getByText('OS responded')).toBeInTheDocument()
  expect(screen.getByText('Default Guard')).toBeInTheDocument()
  expect(screen.getByText(/Off by default\. Compares your defaults/)).toBeInTheDocument()
  for (const name of ['Profiles', 'Backups']) {
    await user.click(screen.getByRole('link', { name }))
    expect(screen.getByRole('heading', { name })).toBeInTheDocument()
  }
  await user.click(screen.getByRole('link', { name: 'History' }))
  expect(screen.getByRole('heading', { name: 'History' })).toBeInTheDocument()
  expect(screen.getByText('Planned for v0.5. This feature is unavailable in v0.2.')).toBeInTheDocument()
})

describe('group default dialog', () => {
  async function openDialog(user: ReturnType<typeof userEvent.setup>) {
    render(<App />)
    await user.click(await screen.findByRole('link', { name: 'File Types' }))
    await user.click(await screen.findByRole('button', { name: 'Set default for a group…' }))
    return screen.findByRole('dialog', { name: 'Choose an app for a group of file types' })
  }

  it('applies the chosen app to every file type in the group and reports the result', async () => {
    mockPlatform()
    const user = userEvent.setup()
    const dialog = await openDialog(user)
    await user.selectOptions(within(dialog).getByRole('combobox', { name: /Group/ }), 'Media')
    await user.click(within(dialog).getByRole('option', { name: /Editor/ }))
    ipc.mockClear()
    await user.click(within(dialog).getByRole('button', { name: 'Always open Media with Editor' }))
    expect(await within(dialog).findByText('2 of 2 updated')).toBeInTheDocument()
    expect(ipc).toHaveBeenCalledWith('plan_change', { key: jpg.key, appQuery: 'com.example.Editor' })
    expect(ipc).toHaveBeenCalledWith('plan_change', { key: jpeg.key, appQuery: 'com.example.Editor' })
    expect(ipc.mock.calls.filter(([command]) => command === 'apply_change')).toHaveLength(2)
  })

  it('reports the file types that failed', async () => {
    mockPlatform({ outcome: 'Failed' })
    const user = userEvent.setup()
    const dialog = await openDialog(user)
    await user.selectOptions(within(dialog).getByRole('combobox', { name: /Group/ }), 'Media')
    await user.click(within(dialog).getByRole('option', { name: /Editor/ }))
    await user.click(within(dialog).getByRole('button', { name: 'Always open Media with Editor' }))
    expect(await within(dialog).findByText('0 of 2 updated')).toBeInTheDocument()
    expect(within(dialog).getByText(/\.jpg: Failed/)).toBeInTheDocument()
  })

  it('selects an application chosen with Other… and rejects one that is not scanned', async () => {
    mockPlatform()
    const user = userEvent.setup()
    const dialog = await openDialog(user)
    pickFile.mockResolvedValueOnce('/Applications/Unknown.app')
    await user.click(within(dialog).getByRole('button', { name: 'Other…' }))
    expect(await within(dialog).findByText(/not in the scanned list/)).toBeInTheDocument()
    pickFile.mockResolvedValueOnce('/Applications/Editor.app')
    await user.click(within(dialog).getByRole('button', { name: 'Other…' }))
    expect(await within(dialog).findByRole('option', { name: /Editor/, selected: true })).toBeInTheDocument()
  })

  it('is not offered where changes are guided', async () => {
    mockPlatform({ guided: true })
    const user = userEvent.setup()
    render(<App />)
    await user.click(await screen.findByRole('link', { name: 'File Types' }))
    await screen.findByText('.jpg')
    expect(screen.queryByRole('button', { name: 'Set default for a group…' })).not.toBeInTheDocument()
  })
})

describe('setup screen', () => {
  function mockSetup(platform: PlatformCapabilities['platform'] = 'MacOs') {
    mockPlatform({ platform })
    const base = ipc.getMockImplementation()!
    ipc.mockImplementation(async (command, args) => command === 'run_setup' || command === 'cancel_setup' ? undefined : base(command, args))
  }

  it('previews with a dry run and streams the installer output', async () => {
    mockSetup()
    const user = userEvent.setup()
    render(<App />)
    await user.click(await screen.findByRole('link', { name: 'Setup' }))
    await user.click(screen.getByRole('button', { name: 'Preview (dry run)' }))
    expect(ipc).toHaveBeenCalledWith('run_setup', { dir: null, mode: 'frontend', profiles: [], ai: null, dryRun: true })
    act(() => { events.handlers['setup-log']({ payload: 'Mode: frontend' }) })
    expect(await screen.findByRole('log')).toHaveTextContent('Mode: frontend')
    act(() => { events.handlers['setup-done']({ payload: 0 }) })
    expect(await screen.findByText('Finished')).toBeInTheDocument()
  })

  it('requires a second click to install and reports a failing exit code', async () => {
    mockSetup()
    const user = userEvent.setup()
    render(<App />)
    await user.click(await screen.findByRole('link', { name: 'Setup' }))
    await user.click(screen.getByRole('radio', { name: /devops/ }))
    await user.click(screen.getByRole('button', { name: 'Install…' }))
    expect(ipc).not.toHaveBeenCalledWith('run_setup', expect.anything())
    await user.click(screen.getByRole('button', { name: 'Confirm install' }))
    expect(ipc).toHaveBeenCalledWith('run_setup', { dir: null, mode: 'devops', profiles: [], ai: null, dryRun: false })
    act(() => { events.handlers['setup-done']({ payload: 2 }) })
    expect(await screen.findByText('Exited with code 2')).toBeInTheDocument()
  })

  it('needs at least one profile in custom mode and sends the chosen ones', async () => {
    mockSetup()
    const user = userEvent.setup()
    render(<App />)
    await user.click(await screen.findByRole('link', { name: 'Setup' }))
    await user.click(screen.getByRole('radio', { name: /custom/ }))
    expect(screen.getByRole('button', { name: 'Preview (dry run)' })).toBeDisabled()
    await user.click(screen.getByRole('checkbox', { name: 'python' }))
    await user.click(screen.getByRole('button', { name: 'Preview (dry run)' }))
    expect(ipc).toHaveBeenCalledWith('run_setup', { dir: null, mode: 'custom', profiles: ['python'], ai: null, dryRun: true })
  })

  it('shows the start error and is unsupported outside macOS', async () => {
    mockSetup()
    const base = ipc.getMockImplementation()!
    ipc.mockImplementation(async (command, args) => {
      if (command === 'run_setup') throw { code: 'not_found', message: 'macbook-dev-setup is not installed.' }
      return base(command, args)
    })
    const user = userEvent.setup()
    render(<App />)
    await user.click(await screen.findByRole('link', { name: 'Setup' }))
    await user.click(screen.getByRole('button', { name: 'Preview (dry run)' }))
    expect(await screen.findByText('macbook-dev-setup is not installed.')).toBeInTheDocument()
    cleanup()
    mockSetup('Linux')
    render(<App />)
    await user.click(await screen.findByRole('link', { name: 'Setup' }))
    expect(await screen.findByText('MacBook setup is only available on macOS')).toBeInTheDocument()
  })
})

describe('filters and accessibility', () => {
  const orphan: ObservedAssociation = { ...jpg, key: { ...jpg.key, value: 'xyz' }, native_type: 'public.xyz', handler: null }
  const shaky: ObservedAssociation = { ...jpg, key: { ...jpg.key, value: 'abc' }, native_type: 'public.abc', confidence: 'Low' }

  async function openFileTypes() {
    const user = userEvent.setup()
    render(<App />)
    await user.click(await screen.findByRole('link', { name: 'File Types' }))
    return user
  }

  it('filters by default status, combines with search and shows an empty state', async () => {
    mockPlatform({ associations: [jpg, orphan, shaky] })
    const user = await openFileTypes()
    await screen.findByText('.xyz')
    await user.click(screen.getByRole('tab', { name: 'No default' }))
    expect(screen.getByText('.xyz')).toBeInTheDocument()
    expect(screen.queryByText('.jpg')).not.toBeInTheDocument()
    await user.click(screen.getByRole('tab', { name: 'Has issues' }))
    expect(screen.getByText('.abc')).toBeInTheDocument()
    expect(screen.queryByText('.xyz')).not.toBeInTheDocument()
    await user.type(screen.getByRole('searchbox'), 'zzz')
    expect(screen.getByText('No matching file types')).toBeInTheDocument()
  })

  it('moves between tabs with arrow keys using a roving tabindex', async () => {
    mockPlatform({ associations: [jpg, orphan] })
    const user = await openFileTypes()
    await screen.findByText('.xyz')
    const tabs = within(screen.getByRole('tablist', { name: 'Association status' })).getAllByRole('tab')
    tabs[0].focus()
    await user.keyboard('{ArrowRight}')
    expect(tabs[1]).toHaveFocus()
    expect(tabs[1]).toHaveAttribute('aria-selected', 'true')
    expect(tabs[0]).toHaveAttribute('tabindex', '-1')
    await user.keyboard('{End}{ArrowRight}')
    expect(tabs[0]).toHaveFocus()
  })

  it('moves focus between row pickers with ArrowDown/ArrowUp', async () => {
    mockPlatform({ associations: [jpg, json] })
    const user = await openFileTypes()
    const first = await screen.findByRole('button', { name: 'Default app for .jpg: Preview' })
    first.focus()
    await user.keyboard('{ArrowDown}')
    expect(screen.getByRole('button', { name: 'Default app for .json: Editor' })).toHaveFocus()
    await user.keyboard('{ArrowUp}')
    expect(first).toHaveFocus()
  })

  it('restores focus to the trigger when a labelled dialog closes', async () => {
    mockPlatform()
    const user = await openFileTypes()
    const trigger = await screen.findByRole('button', { name: 'Default app for .jpg: Preview' })
    await user.click(trigger)
    expect(await screen.findByRole('dialog', { name: 'Choose an app for .jpg' })).toBeInTheDocument()
    await user.keyboard('{Escape}')
    await waitFor(() => expect(trigger).toHaveFocus())
  })
})
