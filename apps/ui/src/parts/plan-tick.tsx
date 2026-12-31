// Plan quota bar and the context ring
import { remaining, resetTime, aspectName, type Frame, type ContextUse } from "@/lib/quota"
import { $t } from "@/lib/i18n"

const Tick = ({ name, part, wording, captions, it }: { name: string; part: number; wording: string; captions?: string; it?: boolean }) => (
  <div className={`hmd_${it ? " it" : ""}`}><span>{name}</span><b>{wording}</b><i aria-hidden="true"><s style={{ width: `${Math.max(part, 1.5)}%` }} /></i>{captions && <small>{captions}</small>}</div>
)
export const PlanTick = ({ K }: { K: Frame[] }) => <>{K.map((k) => { const c = remaining(k), g = resetTime(k.resets_at); return <Tick key={k.window + k.group} name={aspectName(k)} part={c} wording={$t`${c}% left`} captions={g && $t`resets ${g}`} it={c < 20} /> })}</>
export const contextPart = (n: ContextUse) => Math.min(100, Math.round((n.used / n.total) * 100))
export const ContextTick = ({ n }: { n: ContextUse }) => { const c = contextPart(n); return <Tick name={$t`Context for this video`} part={c} wording={$t`${c}% used`} captions={`${Math.round(n.used / 1000)}k / ${n.total >= 1e6 ? n.total / 1e6 + "M" : Math.round(n.total / 1000) + "k"}`} it={c >= 80} /> }
