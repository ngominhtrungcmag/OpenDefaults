import type { ApplicationRef, AssociationKey, CapabilityLevel, PlatformKind } from '../types/opendefaults'

export const capabilityLabels: Record<CapabilityLevel, string> = {
  DirectWrite: 'Direct change',
  GuidedWrite: 'Guided change',
  Read: 'Read-only',
  Unsupported: 'Unsupported',
}

export function associationLabel(key: AssociationKey) {
  if (key.kind === 'Extension') return `.${key.value}`
  if (key.kind === 'Protocol') return `${key.value}:`
  return key.value
}

export function sameAssociationKey(first: AssociationKey, second: AssociationKey) {
  return first.kind === second.kind && first.value === second.value && first.role === second.role
}

export function normalizedAppId(id: string, platform?: PlatformKind) {
  return platform === 'Linux' ? id : id.toLowerCase()
}

export function groupInstalledApps(apps: ApplicationRef[], platform?: PlatformKind) {
  const installed = apps.filter((app) => app.available)
  if (platform !== 'Windows') return installed.map((app) => ({ ...app, native_ids: [app.native_id] }))

  const groups = new Map<string, ApplicationRef & { native_ids: string[] }>()
  for (const app of installed) {
    const path = app.executable_path?.trim().toLowerCase()
    const alias = app.portable_alias?.trim().toLowerCase()
    const id = normalizedAppId(app.native_id, platform)
    const key = path ? `path:${path}` : alias ? `alias:${alias}` : `id:${id}`
    const group = groups.get(key)
    if (!group) {
      groups.set(key, { ...app, native_ids: [app.native_id], supported_types: [...new Set(app.supported_types)] })
      continue
    }
    if (!group.native_ids.some((other) => normalizedAppId(other, platform) === id)) group.native_ids.push(app.native_id)
    group.supported_types = [...new Set([...group.supported_types, ...app.supported_types])]
    group.portable_alias ||= app.portable_alias
  }
  return [...groups.values()]
}

export function platformLabel(platform: PlatformKind) {
  if (platform === 'MacOs') return 'macOS'
  return typeof platform === 'string' ? platform : platform.Other
}

export function canWrite(level?: CapabilityLevel) {
  return level === 'DirectWrite' || level === 'GuidedWrite'
}
