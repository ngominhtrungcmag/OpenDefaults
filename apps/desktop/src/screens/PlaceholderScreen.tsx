export function PlaceholderScreen({ name, version }: { name: string; version: 'v0.4' | 'v0.5' }) {
  return <>
    <h1 id="page-title">{name}</h1>
    <p className="planned-notice muted">Planned for {version}. This feature is unavailable in v0.2.</p>
  </>
}
