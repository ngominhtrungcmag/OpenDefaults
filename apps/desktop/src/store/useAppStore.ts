import { create } from 'zustand'
import { commandError, tauri } from '../lib/tauri'
import type {
  ApplicationRef, AssociationFilter, AssociationKey, Category, ChangeResult, CommandError, DoctorReport,
  ObservedAssociation, PickerRequest, PlatformCapabilities, PreparedPlan, Route,
} from '../types/opendefaults'

type DiscoveryKey = 'capabilities' | 'apps' | 'associations' | 'doctor'
interface PendingChange {
  request: PickerRequest
  app: ApplicationRef
  preparedPlan: PreparedPlan
  changeResult: ChangeResult
}

interface AppState {
  route: Route
  capabilities: PlatformCapabilities | null
  apps: ApplicationRef[]
  associations: ObservedAssociation[]
  doctor: DoctorReport | null
  lastRefreshed: string | null
  loading: boolean
  error: Partial<Record<DiscoveryKey, CommandError>>
  searchQuery: string
  categoryFilter: Category
  associationFilter: AssociationFilter
  preparedPlan: PreparedPlan | null
  planLoading: boolean
  applying: boolean
  verifying: boolean
  changeResult: ChangeResult | null
  changeError: CommandError | null
  pendingChange: PendingChange | null
  navigate: (route: Route) => void
  refresh: (afterChange?: boolean) => Promise<void>
  setSearchQuery: (query: string) => void
  setCategoryFilter: (category: Category) => void
  setAssociationFilter: (filter: AssociationFilter) => void
  preparePlan: (key: AssociationKey, appQuery: string) => Promise<void>
  prepareUndo: (id: string) => Promise<void>
  applyPlan: () => Promise<void>
  verify: () => Promise<void>
  openSettings: (key: AssociationKey) => Promise<void>
  clearChange: () => void
  closeChange: (request: PickerRequest) => void
  resumeChange: () => void
  dismissPendingChange: () => void
}

const changeState = {
  preparedPlan: null, planLoading: false, applying: false, verifying: false,
  changeResult: null, changeError: null,
}

export const useAppStore = create<AppState>((set, get) => {
  let discovery: Promise<void> | undefined
  let discoveryId = 0
  let planRequest = 0

  function clearChange(pendingChange = get().pendingChange) {
    planRequest++
    set({ ...changeState, pendingChange })
  }

  async function runChange(operation: () => Promise<ChangeResult>, phase: 'applying' | 'verifying') {
    if (get().applying || get().verifying || get().planLoading) return
    set({ [phase]: true, changeError: null })
    try {
      const changeResult = await operation()
      const { pendingChange, preparedPlan } = get()
      const update: Partial<AppState> = { changeResult, [phase]: false }
      if (changeResult.outcome === 'Verified') update.pendingChange = null
      else if (pendingChange && phase === 'verifying') {
        const checkedPlan = preparedPlan ?? pendingChange.preparedPlan
        update.pendingChange = { ...pendingChange, app: checkedPlan.plan.desired_handler, preparedPlan: checkedPlan, changeResult }
      }
      set(update)
      if (changeResult.observed_after || changeResult.outcome === 'Verified') void get().refresh(true)
    } catch (error) {
      set({ [phase]: false, changeError: commandError(error) })
    }
  }

  async function loadPlan(fetchPlan: () => Promise<PreparedPlan>) {
    if (get().applying || get().verifying || get().planLoading) return
    const id = ++planRequest
    set({ preparedPlan: null, planLoading: true, changeResult: null, changeError: null })
    try {
      const preparedPlan = await fetchPlan()
      if (id === planRequest) set({ preparedPlan, planLoading: false })
    } catch (error) {
      if (id === planRequest) set({ planLoading: false, changeError: commandError(error) })
    }
  }

  return {
    route: 'overview', capabilities: null, apps: [], associations: [], doctor: null,
    lastRefreshed: null, loading: true, error: {}, searchQuery: '', categoryFilter: 'All', associationFilter: 'all',
    ...changeState, pendingChange: null,
    navigate: (route) => {
      if (route !== get().route) set({ route, searchQuery: '', categoryFilter: 'All', associationFilter: 'all' })
    },
    setSearchQuery: (searchQuery) => set({ searchQuery }),
    setCategoryFilter: (categoryFilter) => set({ categoryFilter }),
    setAssociationFilter: (associationFilter) => set({ associationFilter }),
    refresh: (afterChange) => {
      if (discovery && !afterChange) return discovery
      const id = ++discoveryId
      set({ loading: true })
      discovery = Promise.allSettled([
        tauri.getCapabilities(), tauri.listApps(), tauri.listAssociations(), tauri.getDoctor(),
      ]).then(([capabilities, apps, associations, doctor]) => {
        if (id !== discoveryId) return
        const error: AppState['error'] = {}
        const update: Partial<AppState> = { loading: false, error }
        if (capabilities.status === 'fulfilled') update.capabilities = capabilities.value
        else error.capabilities = commandError(capabilities.reason)
        if (apps.status === 'fulfilled') update.apps = apps.value
        else error.apps = commandError(apps.reason)
        if (associations.status === 'fulfilled') update.associations = associations.value
        else error.associations = commandError(associations.reason)
        if (doctor.status === 'fulfilled') update.doctor = doctor.value
        else error.doctor = commandError(doctor.reason)
        if (!Object.keys(error).length) update.lastRefreshed = new Date().toISOString()
        discovery = undefined
        set(update)
      })
      return discovery
    },
    preparePlan: (key, appQuery) => loadPlan(() => tauri.planChange(key, appQuery)),
    prepareUndo: (id) => loadPlan(() => tauri.planUndo(id)),
    applyPlan: async () => {
      const { preparedPlan, changeResult, changeError } = get()
      if (!preparedPlan || changeResult || changeError) return
      if (!['DirectWrite', 'GuidedWrite'].includes(preparedPlan.plan.capability.write)) return
      await runChange(() => tauri.applyChange(preparedPlan.plan_id), 'applying')
    },
    verify: async () => {
      const { preparedPlan, pendingChange } = get()
      const plan = (preparedPlan ?? pendingChange?.preparedPlan)?.plan
      if (!plan) return
      const expectedNativeType = plan.capability.write === 'DirectWrite'
        ? plan.observed_before?.native_type ?? undefined : undefined
      await runChange(() => tauri.verifyChange(plan.key, plan.desired_handler, expectedNativeType), 'verifying')
    },
    openSettings: (key) => runChange(() => tauri.openSystemSettings(key), 'applying'),
    clearChange,
    closeChange: (request) => {
      const { preparedPlan, changeResult } = get()
      if (preparedPlan && (changeResult?.outcome === 'PendingUser' || changeResult?.outcome === 'Requested')) {
        clearChange({ request, app: preparedPlan.plan.desired_handler, preparedPlan, changeResult })
      } else clearChange()
    },
    resumeChange: () => {
      const pending = get().pendingChange
      if (pending) set({ preparedPlan: pending.preparedPlan, changeResult: pending.changeResult })
    },
    dismissPendingChange: () => clearChange(null),
  }
})
