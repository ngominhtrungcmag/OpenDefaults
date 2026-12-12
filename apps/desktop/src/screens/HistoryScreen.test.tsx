import '@testing-library/jest-dom/vitest'
import { cleanup, render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useAppStore } from '../store/useAppStore'
import { HistoryScreen } from './HistoryScreen'
import type { ChangePlan, HistoryEntry } from '../types/opendefaults'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const ipc = vi.mocked(invoke)
const key = (value: string) => ({ kind: 'Extension' as const, value, role: null })
const app = (name: string) => ({ portable_alias: null, native_id: `${name}.desktop`, name })
const entry = (id: string, value: string, extra: Partial<HistoryEntry> = {}): HistoryEntry => ({
  version: 1, id, timestamp: '2026-12-08T01:00:00Z', key: key(value), before: app('Editor'), after: app('Code'),
  outcome: 'Verified', source: 'desktop', ...extra,
})
const entries = [entry('b', 'md', { outcome: 'Failed', source: 'cli' }), entry('a', 'txt'), entry('c', 'png', { before: null })]
const undoPlan = {
  key: key('md'), desired_handler: { ...app('Editor'), executable_path: null, version: null, available: true, supported_types: [] },
  observed_before: null, native_affected_keys: [], capability: { read: true, write: 'DirectWrite', notes: null }, warnings: [],
} as ChangePlan

beforeEach(() => {
  vi.stubGlobal('__TAURI_INTERNALS__', {})
  ipc.mockReset()
  useAppStore.setState({ searchQuery: '', capabilities: { platform: 'Linux' } as never })
})
afterEach(() => { cleanup(); vi.unstubAllGlobals() })

describe('History', () => {
  it('shows the empty state', async () => {
    ipc.mockResolvedValue([])
    render(<HistoryScreen />)
    expect(await screen.findByText('No changes yet')).toBeInTheDocument()
  })

  it('reports errors with retry', async () => {
    ipc.mockRejectedValueOnce({ code: 'platform_error', message: 'disk unavailable' }).mockResolvedValue([])
    render(<HistoryScreen />)
    expect(await screen.findByRole('alert')).toHaveTextContent('disk unavailable')
    await userEvent.click(screen.getByRole('button', { name: 'Retry' }))
    expect(await screen.findByText('No changes yet')).toBeInTheDocument()
  })

  it('lists entries in the given order and filters by key', async () => {
    ipc.mockResolvedValue(entries)
    render(<HistoryScreen />)
    const table = await screen.findByRole('table', { name: 'Change history' })
    const names = () => within(table).getAllByRole('rowheader').map((row) => row.querySelector('strong')?.textContent)
    expect(names()).toEqual(['.md', '.txt', '.png'])
    expect(within(table).getByText('Failed')).toBeInTheDocument()
    await userEvent.type(screen.getByRole('searchbox', { name: /Search history/ }), 'txt')
    expect(names()).toEqual(['.txt'])
    await userEvent.clear(screen.getByRole('searchbox'))
    await userEvent.type(screen.getByRole('searchbox'), 'zzz')
    expect(await screen.findByText('No matching changes')).toBeInTheDocument()
  })

  it('previews an undo in the plan dialog and applies only after confirmation', async () => {
    ipc.mockImplementation(async (command, args) => {
      if (command === 'list_history') return entries
      if (command === 'plan_undo') { expect(args).toEqual({ id: 'b' }); return { plan_id: 'p1', plan: undoPlan } }
      if (command === 'apply_change') { expect(args).toEqual({ planId: 'p1' }); return { outcome: 'Verified', observed_after: null, error: null } }
    })
    render(<HistoryScreen />)
    await userEvent.click((await screen.findAllByRole('button', { name: /^Undo change for \.md/ }))[0])
    const dialog = await screen.findByRole('dialog', { name: /Review change for/ })
    expect(await within(dialog).findByText('Requested default')).toBeInTheDocument()
    expect(ipc).not.toHaveBeenCalledWith('apply_change', expect.anything())
    await userEvent.click(within(dialog).getByRole('button', { name: 'Confirm' }))
    expect(await within(dialog).findByText('Verified')).toBeInTheDocument()
    expect(ipc).toHaveBeenCalledWith('apply_change', { planId: 'p1' })
  })

  it('shows a clear error when the previous app is missing, and disables undo without a previous default', async () => {
    ipc.mockImplementation(async (command) => {
      if (command === 'list_history') return entries
      throw { code: 'not_found', message: 'previous default "Editor" is not installed, so this change cannot be undone' }
    })
    render(<HistoryScreen />)
    expect(await screen.findByRole('button', { name: /^Undo change for \.png/ })).toBeDisabled()
    await userEvent.click(screen.getAllByRole('button', { name: /^Undo change for \.md/ })[0])
    expect(await screen.findByText(/is not installed/)).toBeInTheDocument()
  })
})
