import { listen } from '@tauri-apps/api/event'
import { create } from 'zustand'
import { commandError, tauri } from '../lib/tauri'
import type { CommandError, GuardSettings, GuardView } from '../types/opendefaults'

interface GuardState {
  guard: GuardView | null
  busy: boolean
  error: CommandError | null
  load: () => Promise<void>
  save: (settings: GuardSettings) => Promise<void>
  checkNow: () => Promise<void>
  /** Follows backend checks (scheduler, tray); returns the unsubscribe function. */
  subscribe: () => () => void
}

export const useGuardStore = create<GuardState>((set, get) => {
  async function run(operation: () => Promise<GuardView>) {
    if (get().busy) return
    set({ busy: true, error: null })
    try { set({ guard: await operation(), busy: false }) } catch (error) { set({ busy: false, error: commandError(error) }) }
  }
  return {
    guard: null, busy: false, error: null,
    load: () => run(tauri.getGuard),
    save: (settings) => run(() => tauri.setGuard(settings)),
    checkNow: () => run(tauri.checkGuardNow),
    subscribe: () => {
      if (!(window as Window & { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__) return () => {}
      let off: (() => void) | undefined
      let closed = false
      listen<GuardView>('guard-status', (event) => set({ guard: event.payload }))
        .then((unlisten) => { if (closed) unlisten(); else off = unlisten })
        .catch(() => {})
      return () => { closed = true; off?.() }
    },
  }
})
