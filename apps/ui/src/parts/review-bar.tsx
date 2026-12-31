// A change that waits for a yes: what it did, before and after, keep or discard. The same in the chat, in Studio and over a timeline.
import { useCallback, useLayoutEffect, useRef, useState, type PointerEvent, type ReactNode } from "react"
import { drawTick, N, still } from "@/lib/motion"
import { patch, read, useStore, work, workOn } from "@/lib/store"
import type { Review, Video } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { Icon } from "./icon"

const rest = (ms: number) => new Promise((r) => setTimeout(r, ms))
type ToScene = (review: Review, i: number) => void

function SceneNumbers({ L, review, toScene }: { L: number[]; review: Review; toScene: ToScene }) {
  return <>{L.map((i, j) => <span key={i} style={{ display: "contents" }}>{j ? (j === L.length - 1 ? $t` and ` : ", ") : ""}<button type="button" className="sceneLink" aria-label={$t`Go to scene ${i + 1}`} onClick={() => toScene(review, i)}>{i + 1}</button></span>)}</>
}
/** Before | After: a click switches fully, holding longer than a beat then releasing goes back. */
function ReviewBar({ review, toScene, number, keep, discard, done, more }: { review: Review; toScene: ToScene; number: (v: boolean) => void; keep: () => void; discard: () => void; done: boolean; /** what else changed */ more?: ReactNode }) {
  const before = useStore((s) => s.before), D = review.changed.filter((i) => !review.outside.includes(i))
  const hold = (e: PointerEvent) => {
    if (e.button) return
    const old = before, at = Date.now(), n = new AbortController(), x = () => { n.abort(); if (!old && Date.now() - at > 350) number(false) }
    number(true)
    addEventListener("pointerup", x, { signal: n.signal }); addEventListener("pointercancel", x, { signal: n.signal })
  }
  return <>
    <div className="xt">
      {D.length > 0 && <b>{$t`Changed `}{D.length > 6 ? $t`${D.length} scene(s)` : <>{$t`scene `}<SceneNumbers L={D} review={review} toScene={toScene} /></>}</b>}
      {review.outside.length > 0 && <small>{$t`Scene `}<SceneNumbers L={review.outside} review={review} toScene={toScene} />{$t` also changed, and you did not ask for that`}</small>}
      {more}
    </div>
    <div className="seg tsw" role="group" aria-label={$t`Compare with previous version`} data-tip={$t`Hold to see the previous version`} data-shortcut="B">
      <button type="button" aria-pressed={before} onPointerDown={hold} onClick={(e) => { if (!e.detail) number(true) }}>{$t`Before`}</button>
      <button type="button" aria-pressed={!before} onClick={() => number(false)}>{$t`After`}</button>
    </div>
    <button type="button" className="sub sm" onClick={discard}>{$t`Discard`}</button>
    <DoneButton wording={$t`Keep|change`} done={done} press={keep} />
  </>
}
/** After the button is clicked, the text makes way for a tick being drawn. */
function DoneButton({ wording, done, press }: { wording: string; done: boolean; press: () => void }) {
  const r = useRef<HTMLButtonElement>(null)
  useLayoutEffect(() => { if (done) drawTick(r.current?.querySelector("svg")) }, [done])
  return <button type="button" className={`primary sm${done ? " done" : ""}`} ref={r} aria-label={done ? "Finished" : undefined} onClick={press}><span>{wording}</span><Icon n="tick" /></button>
}

/** `bar`: null when nothing waits. Right after Keep it stays until the tick is drawn, and only then goes. */
export function useReview(p: Video, toScene: ToScene, more?: ReactNode) {
  const [done, setDone] = useState(false), [em, setEm] = useState(false), busy = useRef(false), last = useRef<{ review: Review; more?: ReactNode } | null>(null)
  if (p.review) last.current = { review: p.review, more }
  const isShown = !!p.review || done
  const number = useCallback((v: boolean, em = false) => { if (v && !read().p?.review) return; setEm(em); patch({ before: v }) }, [])
  const keep = async () => {
    if (busy.current) return
    busy.current = true; setDone(true); number(false)
    const t = Date.now()
    if (await work("accept")) await rest(still() ? 0 : Math.max(0, N.slow + 260 - (Date.now() - t)))
    busy.current = false; setDone(false)
  }
  const discard = async () => {
    if (busy.current) return
    busy.current = true; number(true, true)
    if (!still()) await rest(N.slow)
    if (!(await workOn(p.id, "discard"))) number(false, true)
    busy.current = false
  }
  const shown = last.current
  return { isShown, em, number, bar: shown && <ReviewBar {...shown} toScene={toScene} number={number} keep={() => void keep()} discard={() => void discard()} done={done} /> }
}
