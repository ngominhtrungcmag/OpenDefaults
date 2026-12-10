import { useEffect, useState } from 'react'
import { commandError, tauri } from '../lib/tauri'
import { useGuardStore } from '../store/useGuardStore'
import type { CommandError, PreparedRestore } from '../types/opendefaults'
import { RestoreDialog } from './RestoreDialog'
import { StatusMessage } from './StatusMessage'
import { Button } from './ui/button'

/** Drift notice. Review opens the normal restore preview scoped to drifted keys; nothing is restored without confirmation. */
export function GuardBanner() {
  const { guard, load, subscribe, checkNow } = useGuardStore()
  const [prepared, setPrepared] = useState<PreparedRestore | null>(null)
  const [error, setError] = useState<CommandError | null>(null)
  useEffect(() => { void load(); return subscribe() }, [load, subscribe])
  const count = guard?.status.drifted.length ?? 0
  if (!guard?.settings.enabled || (!count && !prepared)) return null
  return <>
    {count > 0 && <StatusMessage status="Unknown" title={`${count} default${count === 1 ? ' has' : 's have'} drifted from your baseline`}
      detail={error?.message ?? 'Review the changes before anything is restored.'}>
      <div className="pending-actions">
        <Button variant="primary" onClick={() => { setError(null); tauri.planRestoreDrift().then(setPrepared).catch((e) => setError(commandError(e))) }}>Review</Button>
      </div>
    </StatusMessage>}
    <RestoreDialog key={prepared?.plan_id} prepared={prepared} onClose={() => { setPrepared(null); void checkNow() }} />
  </>
}
