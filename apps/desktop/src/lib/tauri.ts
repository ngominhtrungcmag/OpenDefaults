import { invoke } from '@tauri-apps/api/core'
import type { ApplicationRef, BackupInfo, HistoryEntry, PreparedRestore, RestorePlan, AssociationKey, ChangeResult, CommandError, DoctorReport, ObservedAssociation, PlatformCapabilities, PreparedPlan, GuardSettings, GuardView } from '../types/opendefaults'
export function commandError(error: unknown): CommandError { if (error && typeof error === 'object' && 'code' in error && 'message' in error) return { code: String(error.code), message: String(error.message) }; return { code: 'platform_error', message: error instanceof Error ? error.message : 'The desktop command failed.' } }
function ensureRuntime() { if (!(window as Window & { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__) throw { code: 'unavailable', message: 'Open the OpenDefaults desktop app to read your operating system settings.' } satisfies CommandError }
async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> { try { ensureRuntime(); return await invoke<T>(command, args) } catch (error) { throw commandError(error) } }
export const tauri = {
  getCapabilities: () => call<PlatformCapabilities>('get_capabilities'),
  listApps: (filter?: string) => call<ApplicationRef[]>('list_apps', { filter: filter || null }),
  listAssociations: (category?: string, search?: string) => call<ObservedAssociation[]>('list_associations', { category: category || null, search: search || null }),
  getDefault: (key: AssociationKey) => call<ObservedAssociation>('get_default', { key }),
  compatibleApps: (key: AssociationKey) => call<ApplicationRef[]>('compatible_apps', { key }),
  planChange: (key: AssociationKey, appQuery: string) => call<PreparedPlan>('plan_change', { key, appQuery }),
  applyChange: (planId: string) => call<ChangeResult>('apply_change', { planId }),
  verifyChange: (key: AssociationKey, expected: ApplicationRef, expectedNativeType?: string) =>
    call<ChangeResult>('verify_change', { key, expected, expectedNativeType }),
  openSystemSettings: (key?: AssociationKey) => call<ChangeResult>('open_system_settings', { key: key ?? null }),
  runSetup: (args: { dir: string | null; mode: string; profiles: string[]; ai: string | null; dryRun: boolean }) => call<void>('run_setup', args),
  cancelSetup: () => call<void>('cancel_setup'),
  listBackups: () => call<BackupInfo[]>('list_backups'),
  createBackup: () => call<BackupInfo>('create_backup'),
  deleteBackup: (id: string) => call<void>('delete_backup', { id }),
  planRestoreBackup: (id: string) => call<PreparedRestore>('plan_restore_backup', { id }),
  planRestoreFile: (path: string) => call<PreparedRestore>('plan_restore_file', { path }),
  applyRestore: (planId: string) => call<RestorePlan>('apply_restore', { planId }),
  exportProfile: (path: string) => call<number>('export_profile', { path }),
  listHistory: () => call<HistoryEntry[]>('list_history'),
  planUndo: (id: string) => call<PreparedPlan>('plan_undo', { id }),
  getGuard: () => call<GuardView>('get_guard'),
  setGuard: (settings: GuardSettings) => call<GuardView>('set_guard', { settings }),
  checkGuardNow: () => call<GuardView>('check_guard_now'),
  planRestoreDrift: () => call<PreparedRestore>('plan_restore_drift'),
  getDoctor: () => call<DoctorReport>('get_doctor'),
}
