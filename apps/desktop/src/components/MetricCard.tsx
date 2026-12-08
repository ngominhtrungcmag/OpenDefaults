export function MetricCard({ label, count, loading, subtext }: { label: string; count: number | null; loading: boolean; subtext?: string }) {
  return <div className="metric-card" aria-busy={loading}>
    <span className="muted">{label}</span>
    <strong className="metric-value" aria-label={count === null ? (loading ? 'Loading' : 'Unknown') : undefined}>{count?.toLocaleString() ?? '—'}</strong>
    {subtext && <span className="caption muted">{subtext}</span>}
  </div>
}
