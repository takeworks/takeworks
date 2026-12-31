// "Ask an agent to review": it looks at the scenes and rewrites the template text in the box. Nothing is saved until the person saves.
import { useEffect, useRef, useState } from "react"
import { Menu } from "@/components/ui/knowns/menu"
import { loadSettings, send, useStore } from "@/lib/store"
import type { TemplateJob } from "@/lib/types"
import { translate, $t } from "@/lib/i18n"
import { Effect } from "./effect"
import { Icon } from "./icon"

export type Review = { name: string; description: string; look: string; story: string }
type Target = { video?: string; slug?: string }

export function AgentReview({ of, text, use, disabled }: { of: Target; /** what is in the box now */ text: () => { look: string; story: string }; use: (r: Review) => void; disabled?: boolean }) {
  const c = useStore((s) => s.settings), [job, setJob] = useState<TemplateJob | null>(null), [error, setError] = useState(""), [done, setDone] = useState(""), [who, setWho] = useState("")
  const live = useRef(true), id = useRef(""), take = useRef(use)
  take.current = use
  const stop = () => { if (id.current) { void send("template-jobs", { stop: id.current }).catch(() => {}); id.current = "" } setJob(null) }
  useEffect(() => { live.current = true; if (!c) void loadSettings(); return () => { live.current = false; if (id.current) void send("template-jobs", { stop: id.current }).catch(() => {}) } }, [])
  const L = c?.agents.filter((a) => a.signed_in) ?? []
  const start = async (agent: string) => {
    setError(""); setDone(""); setWho(L.find((a) => a.id === agent)?.name ?? "")
    try {
      let j = (await send<TemplateJob[]>("template-jobs", { review: { ...of, ...text(), agent } }))[0]
      id.current = j?.id ?? ""
      while (j?.st === "running" && live.current && id.current === j.id) {
        setJob(j); await new Promise((r) => setTimeout(r, 900))
        j = (await send<TemplateJob[]>("template-jobs")).find((x) => x.id === id.current)!
      }
      if (!live.current || !j || id.current !== j.id) return
      id.current = ""; setJob(null)
      if (j.st === "done" && j.result) { take.current(j.result as Review); setDone(agent) } else setError(translate(j.error))
    } catch (e) { if (live.current) { id.current = ""; setJob(null); setError((e as Error).message) } }
  }
  if (!L.length) return null
  const first = L.find((a) => a.id === c!.agent) ?? L[0]
  return <div className="review_">
    <Effect n={done || first.id} />
    <div aria-live="polite">{job ? <><b>{$t`${who} is reviewing`}</b><small>{translate(job.job)}</small></>
      : done ? <><b>{$t`${who} rewrote it`}</b><small>{$t`Read it, change what you like, then save`}</small></>
      : <><b>{$t`Let an agent review it`}</b><small>{error || $t`It looks at the scenes and describes the style better. Uses one turn of your plan`}</small></>}</div>
    {job ? <button type="button" className="gh sm" onClick={stop}>{$t`Stop`}</button>
      : L.length === 1 ? <button type="button" className="sub sm" disabled={disabled} onClick={() => void start(first.id)}>{done ? $t`Review again` : $t`Review`}</button>
      : <Menu aria-label={$t`Choose the agent`} align="end" trigger={<button type="button" className="sub sm" disabled={disabled}>{done ? $t`Review again` : $t`Review`}<Icon n="textV" /></button>}
          items={L.map((a) => ({ id: a.id, label: a.name, icon: <Effect n={a.id} /> }))} onSelect={(i) => void start(i.id)} />}
  </div>
}
