export type PlatformKind = 'Windows' | 'MacOs' | 'Linux' | { Other: string }
export type AssociationKind = 'Extension' | 'ContentType' | 'Protocol'
export type AssociationRole = 'Viewer' | 'Editor' | 'Shell' | 'All'
export type CapabilityLevel = 'Read' | 'DirectWrite' | 'GuidedWrite' | 'Unsupported'
export type Confidence = 'High' | 'Medium' | 'Low' | 'Unknown'
export type ChangeOutcome = 'Requested' | 'PendingUser' | 'Verified' | 'Failed' | 'Unsupported' | 'Conflict' | 'Unknown'
export interface AssociationKey { kind: AssociationKind; value: string; role: AssociationRole | null }
export interface ApplicationRef { portable_alias: string | null; native_id: string; name: string; executable_path: string | null; version: string | null; available: boolean; supported_types: string[] }
export interface ObservedAssociation { key: AssociationKey; category: string | null; description: string | null; native_type: string | null; handler: ApplicationRef | null; source: string; observed_at: string; confidence: Confidence }
export interface PickerRequest { row: ObservedAssociation; guided: boolean; platform: PlatformKind }
export interface Capability { read: boolean; write: CapabilityLevel; notes: string | null }
export interface PlatformCapabilities { platform: PlatformKind; os_version: string; discovery: boolean; file_associations: Capability; protocol_handlers: Capability; notes: string[] }
export interface ChangePlan { key: AssociationKey; desired_handler: ApplicationRef; observed_before: ObservedAssociation | null; native_affected_keys: string[]; capability: Capability; warnings: string[] }
export interface ChangeResult { outcome: ChangeOutcome; observed_after: ObservedAssociation | null; error: string | null }
export interface DiagnosticCheck { name: string; ok: boolean; detail: string }
export interface DoctorReport { platform: PlatformKind; os_version: string; capabilities: PlatformCapabilities; checks: DiagnosticCheck[]; warnings: string[] }
export interface PreparedPlan { plan_id: string; plan: ChangePlan }
export type RestoreStatus = 'Ready' | 'AlreadySet' | 'MissingApp' | 'Conflict' | 'Error'
export interface RestoreItem { key: AssociationKey; status: RestoreStatus; plan: ChangePlan | null; result: ChangeResult | null; message: string | null }
export interface RestorePlan { profile_name: string; items: RestoreItem[] }
export interface PreparedRestore { plan_id: string; plan: RestorePlan }
export interface HistoryApp { portable_alias: string | null; native_id: string; name: string }
export interface HistoryEntry { version: number; id: string; timestamp: string; key: AssociationKey; before: HistoryApp | null; after: HistoryApp | null; outcome: ChangeOutcome; source: 'desktop' | 'cli' | 'restore' }
export interface BackupInfo { id: string; name: string; created_at: string; entries: number }
export interface GuardSettings { enabled: boolean; baseline_id: string | null; interval_minutes: number }
export interface GuardDriftItem { key: AssociationKey; status: 'Unchanged' | 'MissingDefault' | 'AppUnavailable' | { Changed: { expected: { name: string }; actual: ApplicationRef } } }
export interface GuardStatus { checked_at: string | null; drifted: GuardDriftItem[]; error: string | null }
export interface GuardView { settings: GuardSettings; status: GuardStatus }
export interface CommandError { code: string; message: string }
export type Category = 'All' | 'Code' | 'Media' | 'Documents' | 'Archives'
export type AssociationFilter = 'all' | 'no-default' | 'issues'
export type Route = 'overview' | 'file-types' | 'applications' | 'protocols' | 'profiles' | 'backups' | 'history' | 'settings' | 'setup'
