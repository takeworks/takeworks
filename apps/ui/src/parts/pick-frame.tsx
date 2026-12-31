// The selection box sits on the picture: click to select, drag to move, drag a corner to scale. Drawing around anything else marks an area to talk about
import { useEffect, useRef, useState, type PointerEvent, type RefObject } from "react"
import { deselect, isFixed, manual_edits, pickAt, change, readEdits, undoEdit, itemName, redoEdit, useEdits, handNow } from "@/lib/edits"
import type { TimeSource } from "@/lib/playback-clock"
import type { Note } from "@/lib/types"
import { useStore, view } from "@/lib/store"
import { editor } from "@/lib/editor"
import { preview, startPan } from "@/lib/preview"
import { $t } from "@/lib/i18n"

/** Where the box for a note opens. It never covers the area it is about. `f`: window pixels for each pixel of the video. */
export function besideArea(r: DOMRect, f: number, x: number, y: number, w = 0, h = 0): [number, number] {
  const right = r.left + (x + w / 2) * f + 14, top = r.top + (y - h / 2) * f, bottom = top + h * f + 14, beside = !w || right + 296 < innerWidth
  return [beside ? right : r.left + (x - w / 2) * f, !w ? top - 20 : beside ? top : bottom + 100 < innerHeight ? bottom : top - 104]
}
/** The middle and the size of what was circled. */
export function circled(path: [number, number][]): [number, number, number, number] {
  const X = path.map((q) => q[0]), Y = path.map((q) => q[1]), a = Math.min(...X), b = Math.max(...X), c = Math.min(...Y), d = Math.max(...Y)
  return [(a + b) / 2, (c + d) / 2, Math.max(24, b - a), Math.max(24, d - c)]
}
export const Loop = ({ path, kh }: { path: [number, number][]; kh: { w: number; h: number } }) => <svg className="loop" viewBox={`0 0 ${kh.w} ${kh.h}`} aria-hidden="true"><path d={`M${path.join("L")}Z`} /><path d={`M${path.join("L")}`} /></svg>

export function PickFrame({ aspect, kh, dh, studio, only, ask, back, grab }: { /** the whole picture is selected: a pull outside of the box moves it. x, y: where the hand came down */ grab?: (x: number, y: number) => void; /** comment mode: every click leaves a note */ only: boolean; ask: (x: number, y: number, n: Note) => void; /** in Chat a click that finds nothing plays the video, and the box offers to open the edit panel */ studio: boolean; aspect: RefObject<HTMLDivElement | null>; kh: { w: number; h: number }; dh: TimeSource; back?: (again: boolean) => void }) {
  const item = useEdits((s) => s.item), box = useEdits((s) => s.box), lock = useStore((s) => !!s.p?.running || !!s.p?.review)
  const drag = useRef<{ x: number; y: number; X: number; Y: number; go: boolean; origin: { x: number; y: number }; s: number; played: boolean; room: boolean; center: { x: number; y: number } } | null>(null)
  const [loop, setLoop] = useState<[number, number][] | null>(null), path = useRef<[number, number][]>([])
  const waiting = (e: { clientX: number; clientY: number }) => { const r = aspect.current!.getBoundingClientRect(); return { x: ((e.clientX - r.left) / r.width) * kh.w, y: ((e.clientY - r.top) / r.height) * kh.h } }
  const down = (e: PointerEvent<HTMLElement>, room = false) => {
    if (e.button) return
    e.stopPropagation(); const played = dh.current; dh.a.pause()
    e.currentTarget.setPointerCapture(e.pointerId)
    const { x, y } = waiting(e), { item: m, box: h, L } = readEdits(), o = m ? handNow(m, L) : { x: 0, y: 0, s: 1 }, within = room || (!only && !!m && !isFixed(m) && !!h && x >= h.x - 8 && x <= h.x + h.w + 8 && y >= h.y - 8 && y <= h.y + h.h + 8)
    drag.current = { x, y, X: e.clientX, Y: e.clientY, go: false, origin: { x: o.x, y: o.y }, s: o.s, played, room, center: h ? { x: h.x + h.w / 2, y: h.y + h.h / 2 } : { x, y } }
    if (!within) { drag.current.center.x = NaN; path.current = [[x, y]] }
  }
  const current = (e: PointerEvent) => {
    const k = drag.current
    if (!k) return
    const draws = Number.isNaN(k.center.x)
    if (draws && !only && !k.go && !e.altKey && preview().zoom > 1 && !readEdits().item && !editor().picked.length) { if (Math.hypot(e.clientX - k.X, e.clientY - k.Y) > 4) { drag.current = null; startPan({ clientX: k.X, clientY: k.Y }); if (k.played) dh.play() } return }
    if (draws && grab && !k.go && !e.altKey) { if (Math.hypot(e.clientX - k.X, e.clientY - k.Y) > 4) { drag.current = null; grab(k.X, k.Y) } return }
    if (!k.go && Math.hypot(e.clientX - k.X, e.clientY - k.Y) < (draws ? 8 : 4)) return
    if (!k.go && draws) deselect()
    k.go = true
    const { x, y } = waiting(e)
    if (draws) { path.current.push([Math.round(Math.min(kh.w, Math.max(0, x))), Math.round(Math.min(kh.h, Math.max(0, y)))]); return setLoop([...path.current]) }
    if (k.room) manual_edits({ s: Math.round(Math.min(8, Math.max(0.05, (k.s * Math.hypot(x - k.center.x, y - k.center.y)) / Math.max(12, Math.hypot(k.x - k.center.x, k.y - k.center.y)))) * 100) / 100 }, "room")
    else { const dx = x - k.x, dy = y - k.y, landscape = e.shiftKey && Math.abs(dx) >= Math.abs(dy), read_ = e.shiftKey && !landscape; change(k.origin, read_ ? 0 : dx, landscape ? 0 : dy) }
  }
  const note = (x: number, y: number, w = 0, h = 0) => {
    const r = aspect.current!.getBoundingClientRect()
    ask(...besideArea(r, r.width / kh.w, x, y, w, h), { a: +dh.t.toFixed(2), x: Math.round(x), y: Math.round(y), ...(w ? { w: Math.round(w), h: Math.round(h) } : {}), text: "" })
  }
  const up = (e: PointerEvent) => {
    const k = drag.current; drag.current = null; setLoop(null)
    if (!k || k.room) return
    if (k.go && Number.isNaN(k.center.x)) return note(...circled(path.current))
    if (k.go) return
    if (only) return note(k.x, k.y)
    pickAt(k.x, k.y, e.detail > 1, studio ? undefined : () => { if (!k.played) dh.play() })
  }

  const undoAll = useRef(back); undoAll.current = back
  useEffect(() => {
    const shortcut = (e: KeyboardEvent) => {
      const T = e.target as Element
      if (T.closest("input,textarea,[contenteditable],[role=menu],dialog")) return
      const s = readEdits(), cm = e.metaKey || e.ctrlKey
      if (cm && !e.altKey && e.code === "KeyZ") { if (undoAll.current) { e.preventDefault(); e.stopPropagation(); return undoAll.current(e.shiftKey) } if (e.shiftKey ? !s.redo.length : !s.undo.length) return; e.preventDefault(); e.stopPropagation(); return e.shiftKey ? redoEdit() : undoEdit() }
      if (!s.item || cm || e.altKey) return
      const m = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key]
      if (m && !isFixed(s.item) && !T.closest("[role=separator],[role=slider],[role=radio],[role=tab]")) { const b = e.shiftKey ? 20 : 2; change(handNow(s.item), m[0]! * b, m[1]! * b, "shortcut") }
      else if (e.key === "Escape") deselect()
      else if ((e.key === "Backspace" || e.key === "Delete") && !isFixed(s.item)) { manual_edits({ hidden: 1 }); deselect() }
      else return
      e.preventDefault(); e.stopPropagation()
    }
    addEventListener("keydown", shortcut, true)
    return () => { removeEventListener("keydown", shortcut, true); deselect() }
  }, [])

  const pc = (v: number, t: number) => `${(v / t) * 100}%`
  return (
    <>
      <button className="hit hc_" aria-label={only ? $t`Add a note to this frame` : $t`Select something in the picture to edit`} onPointerDown={down} onPointerMove={current} onPointerUp={up} onPointerCancel={() => { drag.current = null; setLoop(null) }} onClick={(e) => { if (!e.detail) { if (only) note(kh.w / 2, kh.h / 2); else dh.play() } }} />
      {loop && <Loop path={loop} kh={kh} />}
      {item && item.k !== "3d" && box && <div className="kc_" style={{ left: pc(box.x, kh.w), top: pc(box.y, kh.h), width: pc(box.w, kh.w), height: pc(box.h, kh.h) }}>
        <span className={box.y < kh.h * 0.05 ? "tail" : ""} style={{ marginLeft: `calc(var(--fit, 1) * ${Math.max(0, -box.x)}px)` }}>{itemName({ ...item, label: "" })}{!studio && <button type="button" onClick={() => view("studio")}>{$t`Edit|by hand`}</button>}</span>
        {!lock && !isFixed(item) && <i role="presentation" onPointerDown={(e) => down(e, true)} onPointerMove={current} onPointerUp={up} onPointerCancel={() => { drag.current = null }} />}
      </div>}
    </>
  )
}
