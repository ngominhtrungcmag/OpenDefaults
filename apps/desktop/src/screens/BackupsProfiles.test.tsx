import '@testing-library/jest-dom/vitest'
import { cleanup, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { BackupsScreen } from './BackupsScreen'
import { ProfilesScreen } from './ProfilesScreen'
import type { BackupInfo, ChangePlan, RestoreItem, RestorePlan } from '../types/opendefaults'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const dialog = vi.hoisted(() => ({ open: vi.fn(), save: vi.fn() }))
vi.mock('@tauri-apps/plugin-dialog', () => dialog)
const ipc = vi.mocked(invoke)
const key = (value: string) => ({ kind: 'Extension' as const, value, role: null })
const handler = { portable_alias: null, native_id: 'ed', name: 'Editor', executable_path: null, version: null, available: true, supported_types: [] }
const plan = { desired_handler: handler } as unknown as ChangePlan
const item = (value: string, status: RestoreItem['status'], extra: Partial<RestoreItem> = {}): RestoreItem =>
  ({ key: key(value), status, plan: status === 'Ready' ? plan : null, result: null, message: null, ...extra })
const restore: RestorePlan = {
  profile_name: 'Snapshot',
  items: [item('md', 'Ready'), item('txt', 'AlreadySet'), item('png', 'MissingApp', { message: 'No installed app matches.' }), item('rs', 'Ready')],
}
const snapshot: BackupInfo = { id: '11111111-1111-4111-8111-111111111111', name: 'Snapshot', created_at: '2026-12-08T01:00:00Z', entries: 4 }

beforeEach(() => { vi.stubGlobal('__TAURI_INTERNALS__', {}); ipc.mockReset(); dialog.open.mockReset(); dialog.save.mockReset() })
afterEach(() => { cleanup(); vi.unstubAllGlobals() })

describe('Backups', () => {
  it('shows the empty state, then creates a snapshot', async () => {
    let list: BackupInfo[] = []
    ipc.mockImplementation(async (command) => {
      if (command === 'list_backups') return list
      if (command === 'create_backup') { list = [snapshot]; return snapshot }
    })
    render(<BackupsScreen />)
    expect(await screen.findByText('No snapshots yet')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Create snapshot' }))
    const table = await screen.findByRole('table', { name: 'Snapshots' })
    expect(within(table).getByText('Snapshot', { selector: 'strong' })).toBeInTheDocument()
    expect(within(table).getByText('4')).toBeInTheDocument()
  })

  it('reports list errors with retry', async () => {
    ipc.mockRejectedValueOnce({ code: 'platform_error', message: 'disk unavailable' }).mockResolvedValue([])
    render(<BackupsScreen />)
    expect(await screen.findByRole('alert')).toHaveTextContent('disk unavailable')
    await userEvent.click(screen.getByRole('button', { name: 'Retry' }))
    expect(await screen.findByText('No snapshots yet')).toBeInTheDocument()
  })

  it('previews per-key status, confirms, and reports partial results', async () => {
    ipc.mockImplementation(async (command, args) => {
      if (command === 'list_backups') return [snapshot]
      if (command === 'plan_restore_backup') return { plan_id: 'p1', plan: restore }
      if (command === 'apply_restore') {
        expect(args).toEqual({ planId: 'p1' })
        return { ...restore, items: restore.items.map((row) => row.status !== 'Ready' ? row
          : row.key.value === 'md' ? { ...row, result: { outcome: 'Verified', observed_after: null, error: null } }
            : { ...row, status: 'Error', message: 'write failed' }) }
      }
    })
    render(<BackupsScreen />)
    await userEvent.click(await screen.findByRole('button', { name: /Preview restore/ }))
    const dialogEl = await screen.findByRole('dialog')
    const rows = within(within(dialogEl).getByRole('list', { name: 'Restore items' })).getAllByRole('listitem')
    expect(rows.map((row) => row.querySelector('.status-pill')?.textContent)).toEqual(['Ready', 'Already set', 'App missing', 'Ready'])
    expect(ipc).not.toHaveBeenCalledWith('apply_restore', expect.anything())
    await userEvent.click(within(dialogEl).getByRole('button', { name: 'Restore 2 defaults' }))
    expect(await within(dialogEl).findByText('1 of 2 applied defaults verified')).toBeInTheDocument()
    expect(within(dialogEl).getByText(/write failed/)).toBeInTheDocument()
    expect(within(dialogEl).getByText('Verified')).toBeInTheDocument()
  })

  it('shows Pending user action for guided Windows items', async () => {
    ipc.mockImplementation(async (command) => {
      if (command === 'list_backups') return [snapshot]
      if (command === 'plan_restore_backup') return { plan_id: 'p1', plan: { ...restore, items: [item('md', 'Ready')] } }
      if (command === 'apply_restore') return { ...restore, items: [item('md', 'Ready', { result: { outcome: 'PendingUser', observed_after: null, error: null } })] }
    })
    render(<BackupsScreen />)
    await userEvent.click(await screen.findByRole('button', { name: /Preview restore/ }))
    await userEvent.click(await screen.findByRole('button', { name: 'Restore 1 default' }))
    expect(await screen.findByText('Pending user action')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Open System Settings' })).toBeInTheDocument()
  })

  it('deletes only after confirmation', async () => {
    let list = [snapshot]
    ipc.mockImplementation(async (command) => {
      if (command === 'list_backups') return list
      if (command === 'delete_backup') { list = [] }
    })
    render(<BackupsScreen />)
    await userEvent.click(await screen.findByRole('button', { name: /^Delete Snapshot/ }))
    await userEvent.click(await screen.findByRole('button', { name: 'Cancel' }))
    expect(ipc).not.toHaveBeenCalledWith('delete_backup', expect.anything())
    await userEvent.click(screen.getByRole('button', { name: /^Delete Snapshot/ }))
    await userEvent.click(await screen.findByRole('button', { name: 'Delete snapshot' }))
    await waitFor(() => expect(ipc).toHaveBeenCalledWith('delete_backup', { id: snapshot.id }))
    expect(await screen.findByText('No snapshots yet')).toBeInTheDocument()
  })
})

describe('Profiles', () => {
  it('exports to the chosen file and ignores a cancelled dialog', async () => {
    ipc.mockResolvedValue(3)
    dialog.save.mockResolvedValueOnce(null).mockResolvedValueOnce('/tmp/p.json')
    render(<ProfilesScreen />)
    await userEvent.click(screen.getByRole('button', { name: 'Export to file…' }))
    await waitFor(() => expect(dialog.save).toHaveBeenCalledTimes(1))
    expect(ipc).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'Export to file…' }))
    expect(await screen.findByText('Exported 3 defaults to /tmp/p.json.')).toBeInTheDocument()
    expect(ipc).toHaveBeenCalledWith('export_profile', { path: '/tmp/p.json' })
  })

  it('imports a file into the preview flow and surfaces invalid files', async () => {
    dialog.open.mockResolvedValue('/tmp/p.json')
    ipc.mockRejectedValueOnce({ code: 'invalid_input', message: 'invalid profile: bad' })
      .mockResolvedValueOnce({ plan_id: 'p2', plan: restore })
    render(<ProfilesScreen />)
    await userEvent.click(screen.getByRole('button', { name: 'Import from file…' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('invalid profile: bad')
    await userEvent.click(screen.getByRole('button', { name: 'Import from file…' }))
    expect(await screen.findByRole('dialog', { name: /Review restore for Snapshot/ })).toBeInTheDocument()
    expect(ipc).toHaveBeenLastCalledWith('plan_restore_file', { path: '/tmp/p.json' })
  })
})
