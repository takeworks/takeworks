// Button to view the video's context and the plan limits (5 hours, weekly). Separate from the model picker, and viewable even while the agent is working.
import { useEffect, useRef, useState } from "react"
import { Button } from "@/components/ui/knowns/button"
import { Popover } from "@/components/ui/knowns/popover"
import { remaining, limitsOf, almostOut, useQuota, useContextUse, type ContextUse } from "@/lib/quota"
import { useStore } from "@/lib/store"
import { $t } from "@/lib/i18n"
import { contextPart, PlanTick, ContextTick } from "./plan-tick"

/** The outer ring is the video's context, the inner ring is the 5 hour limit. Outside the home page there is only the limit. */
function TwoRings({ L }: { L: { part: number; needs: boolean }[] }) {
  return <svg className="hv_" viewBox="0 0 20 20" aria-hidden="true">{L.map(({ part, needs }, i) => {
    const r = L.length > 1 ? (i ? 3.6 : 7.9) : 7, v = 2 * Math.PI * r
    return <g key={i} className={needs ? "it" : ""}><circle cx="10" cy="10" r={r} /><circle cx="10" cy="10" r={r} strokeDasharray={`${(v * Math.max(part, 2)) / 100} ${v}`} transform="rotate(-90 10 10)" /></g>
  })}</svg>
}

export function QuotaButton({ video, running }: { video?: string; running?: boolean }) {
  const c = useStore((s) => s.settings), a = c?.agents.find((x) => x.id === c.agent), [open, setOpen] = useState(false), [pace, setPace] = useState(0), pin = useRef(false), button = useRef<HTMLButtonElement>(null), timer = useRef(0)
  // shows on hover, hides when the mouse leaves; click to keep it open until you click outside
  const cheap = (v: boolean, waiting: number) => { clearTimeout(timer.current); timer.current = window.setTimeout(() => { if (v || !pin.current) setOpen(v) }, waiting) }
  const change = (v: boolean, fromButton = false) => { clearTimeout(timer.current); if (!v && fromButton && !pin.current) { pin.current = true; return } pin.current = v; setOpen(v) }
  const mouse = { onPointerEnter: (e: React.PointerEvent) => { if (e.pointerType === "mouse") cheap(true, 90) }, onPointerLeave: (e: React.PointerEvent) => { if (e.pointerType === "mouse") cheap(false, 180) } }
  useEffect(() => () => clearTimeout(timer.current), [])
  useEffect(() => { if (!running && !open) return; const h = setInterval(() => setPace((n) => n + 1), 60_000); return () => clearInterval(h) }, [running, open])
  const k = `${open}${running}${pace}`, h = useQuota(a && ["codex", "claude", "agy"].includes(a.id) ? a.id : undefined, k), n0 = useContextUse(video, k), sceneLink: ContextUse | null = n0?.agent === a?.id ? n0 : null
  const cost = useStore((s) => (video && s.p?.id === video ? s.p.cost : 0) || 0)
  if (!a || ["byok", "grok", "cursor"].includes(a.id)) return null
  const K = limitsOf(h, a.model || a.default_model), ended = almostOut(K), lying = K.find((x) => x.window === "5h") ?? K[0], api = a.id === "api"
  if (api && !video) return null
  const L = [...(video ? [{ part: sceneLink ? contextPart(sceneLink) : 0, needs: !!sceneLink && contextPart(sceneLink) >= 80 }] : []), ...(lying || !video ? [{ part: lying ? 100 - remaining(lying) : 0, needs: !!lying && remaining(lying) < 20 }] : [])]
  return (
    <Popover open={open} onOpenChange={(v) => change(v, !!button.current?.matches(":hover"))} focusOnOpen={false} side="top" align="end" aria-label={$t`Context and limits`} trigger={
      <Button ref={button} variant="ghost" size="sm" aria-label={$t`Context and limits`} className="nhm_" {...mouse}><span className="nhc_"><TwoRings L={L} />{ended && <em>{$t`${remaining(ended)}% left`}</em>}</span></Button>
    }>
      <div className="hmp_" {...mouse}>
        {video && <section><h4>{$t`This video`}</h4>{sceneLink ? <ContextTick n={sceneLink} /> : <p>{$t`No session with ${a.name} yet.`}</p>}{api && cost > 0 && <p>{$t`$${cost < 0.01 ? "<0.01" : cost.toFixed(2)} used on this video`}</p>}</section>}
        {!api && <section><h4>{h?.plan ? `${a.name} ${h.plan[0].toUpperCase()}${h.plan.slice(1)}` : a.name}</h4>{K.length ? <PlanTick K={K} /> : <p>{h ? $t`${a.name} doesn’t share its limits.` : $t`Checking limits`}</p>}</section>}
      </div>
    </Popover>
  )
}
