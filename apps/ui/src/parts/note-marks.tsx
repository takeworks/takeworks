// The notes on the picture, in the view they were made in: a number at the place, and the area that was circled
import { useMemo, useRef } from "react"
import { animate, C, leave, N } from "@/lib/motion"
import { useTime, type TimeSource } from "@/lib/playback-clock"
import { isOf } from "@/lib/notes"
import { shownView, useStore } from "@/lib/store"
import type { Note } from "@/lib/types"
import { List } from "./common"

/** Seconds around its moment in which a note is seen. */
const NEAR = 0.8
const when = (n: Note) => n.at ?? n.a

export function NoteMarks({ clock, kh, asking }: { /** the time of the video, not of its page */ clock: TimeSource; kh: { w: number; h: number }; /** the note being written, so its area stays visible */ asking?: Note }) {
  const all = useStore((s) => s.notes), view = useStore(shownView), box = useRef<HTMLDivElement>(null)
  const pins = useMemo(() => all.map((n, i) => ({ n, i })).filter(({ n }) => n.x != null && isOf(n, view)), [all, view])
  useTime(clock, () => box.current?.querySelectorAll<HTMLElement>(".pin,.area").forEach((e) => e.classList.toggle("far", Math.abs(+e.dataset.a! - clock.t) > NEAR)))
  const at = (v: number, side: number) => `${(v / side) * 100}%`
  return <div className="noteMarks" ref={box}>
    {[...pins.map((q) => q.n), ...(asking ? [asking] : [])].filter((n) => n.w).map((n) => <span key={n.k ?? "new"} className="area" data-a={when(n)} style={{ left: at(n.x! - n.w! / 2, kh.w), top: at(n.y! - n.h! / 2, kh.h), width: at(n.w!, kh.w), height: at(n.h!, kh.h) }} />)}
    <List key={view} ds={pins} lock={(q) => q.n.k!} go={leave} mentions={(e) => {
      animate(e, [{ transform: "translateY(-30px)" }, { transform: "none" }], { duration: N.now, easing: C.now })
      animate(e, [{ opacity: 0 }, { opacity: 1 }], { duration: N.fast })
    }}>{({ n, i }) => <span className="pin" data-n={n.k} data-a={when(n)} style={{ left: at(n.x! - (n.w ?? 0) / 2, kh.w), top: at(n.y! - (n.h ?? 0) / 2, kh.h) }}>{i + 1}</span>}</List>
  </div>
}
