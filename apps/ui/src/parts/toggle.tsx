export function Toggle({ enabled, change, name, lock }: { enabled: boolean; change: (b: boolean) => void; name: string; lock?: boolean }) {
  return <button type="button" role="switch" aria-checked={enabled} aria-label={name} disabled={lock} className="ctac_" onClick={() => change(!enabled)}><i /></button>
}
