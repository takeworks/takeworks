// When the job is stuck: if the plan is used up, say clearly when it will be back and allow switching agents; otherwise show the error as is
import { ReportButton } from "@/parts/problem-report"
import { serverText } from "@/lib/format"
import { remaining, resetTime, limitsOf, aspectName, useQuota } from "@/lib/quota"
import { patch, call, work, workOn, useStore } from "@/lib/store"
import type { Video } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { Icon } from "./icon"

export function Stuck({ p }: { p: Video }) {
  const c = useStore((s) => s.settings), a = c?.agents.find((x) => x.id === c.agent), h = useQuota(a?.id, p.error)
  const ended = limitsOf(h, a?.model || a?.default_model || "").filter((k) => remaining(k) < 1).sort((x, y) => +(y.window === "week") - +(x.window === "week"))[0] // if the weekly plan is used up, you have to wait for the week, even if the 5 hour limit reopens
  const recorded = <button className={ended ? "sub sm" : "primary sm"} onClick={() => work("next")}>{$t`Retry this step`}</button>
  if (!ended || !c || !a) return <div className="err"><b>{p.needs_user ? $t`This needs you` : <><Icon n="renew" />{$t`Stopped halfway`}</>}</b><p>{serverText(p.error)} {!p.needs_user && $t`What is finished is kept.`}</p><div className="mcpN_">{recorded}<ReportButton id={p.id} /></div></div>
  const at = resetTime(ended.resets_at), change = async (id: string) => { try { patch({ settings: await call("settings", { agent: id }) }); await workOn(p.id, "next") } catch { /* goi already reported */ } }
  return (
    <div className="err"><b>{$t`${a.name} has reached its plan limit`}</b>
      <p>{at ? $t`${aspectName(ended)}: available again from ${at}.` : aspectName(ended)} {$t`Your progress is safe. Another agent can pick up from this step.`}</p>
      <div className="mcpN_">{c.agents.filter((x) => x.signed_in && x.id !== a.id).map((x, i) => <button key={x.id} className={i ? "sub sm" : "primary sm"} onClick={() => void change(x.id)}>{$t`Continue with ${x.name}`}</button>)}{recorded} <ReportButton id={p.id} /></div>
    </div>
  )
}
