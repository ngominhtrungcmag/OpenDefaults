import type { ReactNode } from 'react'

export function MetricCard({ label, count, loading, subtext, icon }: {
  label: string
  count: number | null
  loading: boolean
  subtext?: string
  icon?: ReactNode
}) {
  return <div className="metric-card" aria-busy={loading}>
    <span className="muted">{label}</span>
    {icon && <span className="metric-icon" aria-hidden="true">{icon}</span>}
    <strong className="metric-value" aria-label={count === null ? (loading ? 'Loading' : 'Unknown') : undefined}>{count?.toLocaleString() ?? '—'}</strong>
    {subtext && <span className="caption muted">{subtext}</span>}
  </div>
}
