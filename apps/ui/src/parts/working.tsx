// The stack of videos in progress is in the top bar: visible anywhere in the app, click to open each one
import { useEffect, useMemo, useRef, useState } from "react"
import { Popover } from "@/components/ui/knowns/popover"
import { animate, drawTick, leave } from "@/lib/motion"
import { clearJustDone, go, useStore } from "@/lib/store"
import type { Outcome, VideoBrief } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { Icon } from "./icon"
import { STEPS } from "./step-list"
import { List, ElapsedTime } from "./common"

const NAMES: Record<Outcome, string> = { done: $t`Done|all`, waiting: $t`Your turn`, stuck: $t`Stopped halfway` }
const jobs = (p: VideoBrief) => STEPS.find((b) => b[0] === p.current)?.[1] ?? $t`Editing`

const Cover = ({ p }: { p: VideoBrief }) => (p.picture ? <img src={`/p/${p.id}/shots/${p.picture}?${p.version}`} alt="" /> : <i className="no" />)

function Card({ p, k, open }: { p: VideoBrief; k?: Outcome; open: () => void }) {
  const head = useRef<HTMLElement>(null)
  useEffect(() => { if (k === "done") drawTick(head.current?.querySelector("svg")) }, [k])
  return <>
    <button className="jobCard_" onClick={open}>
      <Cover p={p} />
      <span><b>{p.name}</b><small ref={head}>{k ? <>{k === "waiting" ? <i className="cd" /> : <Icon n={k === "done" ? "tick" : "renew"} />}{NAMES[k]}</> : <>{jobs(p)}{p.started ? <ElapsedTime started={p.started} /> : null}</>}</small></span>
    </button>
    {k && <button className="gh sq sm jobHide_" aria-label={$t`Hide ${p.name}`} onClick={() => clearJustDone(p.id)}><Icon n="x" /></button>}
  </>
}

export function Working() {
  const DS = useStore((s) => s.ds), justDone = useStore((s) => s.justDone), id = useStore((s) => s.id), [open, setOpen] = useState(false), button = useRef<HTMLButtonElement>(null)
  // Items that need the user to look come first, then the newest video
  const ds = useMemo(() => DS.filter((p) => p.id !== id && (p.running || justDone[p.id])).sort((a, b) => +!!justDone[b.id] - +!!justDone[a.id]), [DS, justDone, id])
  const done = ds.filter((p) => justDone[p.id]), running = ds.length - done.length, head = ds[0], k = head && justDone[head.id], doneCount = useRef(0)
  useEffect(() => { // bounce gently once when one has just finished
    if (done.length > doneCount.current) animate(button.current, [{ transform: "scale(1)" }, { transform: "scale(1.06)" }, { transform: "scale(1)" }], { duration: 280 })
    doneCount.current = done.length
  }, [done.length])
  useEffect(() => { if (!ds.length) setOpen(false) }, [ds.length])
  if (!head) return <span className="sr-only" role="status" />
  const wording = k ? NAMES[k] : running > 1 ? $t`Making ${running} videos` : jobs(head)
  return <>
    <span className="sr-only" role="status">{k ? `${head.name}: ${NAMES[k]}` : ""}</span>
    <Popover open={open} onOpenChange={setOpen} align="end" className="jobsMenu_" aria-label={$t`Videos in progress`} trigger={
      <button className="gh" id="jobs-button" ref={button} data-k={k} aria-label={$t`Videos in progress` + ": " + wording}>
        <span className="jobsStack_" aria-hidden="true">{ds.slice(0, 3).map((p) => <Cover key={p.id} p={p} />)}</span>
        <span className="jobsText_">{wording}</span>{!k && running === 1 && head.started ? <ElapsedTime started={head.started} /> : null}{k && ds.length > 1 && <em>+{ds.length - 1}</em>}
      </button>}>
      <ul>
        <List ds={ds} lock={(p) => p.id} go={leave}>{(p) => <li><Card p={p} k={justDone[p.id]} open={() => { setOpen(false); go("v/" + p.id) }} /></li>}</List>
      </ul>
    </Popover>
  </>
}
