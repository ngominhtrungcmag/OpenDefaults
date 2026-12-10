import '@testing-library/jest-dom/vitest'
import { cleanup, render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { GuardBanner } from '../components/GuardBanner'
import { useGuardStore } from '../store/useGuardStore'
import { SettingsScreen } from './SettingsScreen'
import type { BackupInfo, GuardSettings, GuardView } from '../types/opendefaults'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const ipc = vi.mocked(invoke)
const baseline: BackupInfo = { id: '11111111-1111-4111-8111-111111111111', name: 'Baseline', created_at: '2026-12-08T01:00:00Z', entries: 3 }
const drifted = { key: { kind: 'Extension' as const, value: 'md', role: null }, status: 'MissingDefault' as const }
const view = (settings: Partial<GuardSettings> = {}, status: Partial<GuardView['status']> = {}): GuardView => ({
  settings: { enabled: false, baseline_id: null, interval_minutes: 10, ...settings },
  status: { checked_at: null, drifted: [], error: null, ...status },
})

function mockIpc(initial: GuardView) {
  let current = initial
  ipc.mockImplementation(async (command, args) => {
    if (command === 'get_guard') return current
    if (command === 'list_backups') return [baseline]
    if (command === 'set_guard') return (current = { ...current, settings: (args as { settings: GuardSettings }).settings })
    if (command === 'check_guard_now') return (current = view(current.settings, { checked_at: '2026-12-10T01:00:00Z', drifted: [drifted] }))
    if (command === 'plan_restore_drift') return { plan_id: 'p1', plan: { profile_name: 'Baseline', items: [{ key: drifted.key, status: 'Ready', plan: null, result: null, message: null }] } }
    if (command === 'get_capabilities') return null
  })
}

beforeEach(() => { vi.stubGlobal('__TAURI_INTERNALS__', {}); ipc.mockReset(); useGuardStore.setState({ guard: null, busy: false, error: null }) })
afterEach(() => { cleanup(); vi.unstubAllGlobals() })

describe('Default Guard settings', () => {
  it('is off by default and cannot be enabled without a baseline', async () => {
    mockIpc(view())
    render(<SettingsScreen />)
    const toggle = await screen.findByRole('checkbox', { name: /Enable Default Guard/ })
    expect(toggle).not.toBeChecked()
    expect(toggle).toBeDisabled()
    expect(screen.getByText('Not checked yet.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Check now' })).toBeDisabled()
  })

  it('saves baseline, enables, and shows the check result', async () => {
    mockIpc(view())
    render(<SettingsScreen />)
    await userEvent.selectOptions(await screen.findByLabelText('Baseline snapshot'), baseline.id)
    await userEvent.click(screen.getByRole('checkbox', { name: /Enable Default Guard/ }))
    expect(ipc).toHaveBeenLastCalledWith('set_guard', { settings: { enabled: true, baseline_id: baseline.id, interval_minutes: 10 } })
    await userEvent.selectOptions(screen.getByLabelText('Check every'), '30')
    expect(ipc).toHaveBeenLastCalledWith('set_guard', { settings: { enabled: true, baseline_id: baseline.id, interval_minutes: 30 } })
    await userEvent.click(screen.getByRole('button', { name: 'Check now' }))
    expect(await screen.findByText(/1 drifted since/)).toBeInTheDocument()
  })

  it('reports errors with retry', async () => {
    ipc.mockRejectedValueOnce({ code: 'platform_error', message: 'config unreadable' })
    ipc.mockResolvedValue([])
    render(<SettingsScreen />)
    expect(await screen.findByText('config unreadable')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Retry' })).toBeInTheDocument()
  })
})

describe('Default Guard banner', () => {
  it('renders nothing when Guard is off or there is no drift', async () => {
    mockIpc(view({ enabled: false, baseline_id: baseline.id }, { drifted: [drifted] }))
    const { container } = render(<GuardBanner />)
    await vi.waitFor(() => expect(ipc).toHaveBeenCalledWith('get_guard', undefined))
    expect(container).toBeEmptyDOMElement()
  })

  it('opens the scoped restore preview on Review without restoring', async () => {
    mockIpc(view({ enabled: true, baseline_id: baseline.id }, { checked_at: '2026-12-10T01:00:00Z', drifted: [drifted] }))
    render(<GuardBanner />)
    expect(await screen.findByText('1 default has drifted from your baseline')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Review' }))
    const dialog = await screen.findByRole('dialog')
    expect(within(dialog).getByRole('list', { name: 'Restore items' })).toBeInTheDocument()
    expect(ipc).not.toHaveBeenCalledWith('apply_restore', expect.anything())
  })
})
