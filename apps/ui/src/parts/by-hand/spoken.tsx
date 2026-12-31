// The caption on the picture. A drag moves all of them, its corners change their size, a double click goes to its words
import { useEffect, useLayoutEffect, useRef, useState, type PointerEvent as Press } from "react"
import { captionAt, indexOf, stepPicture, type CaptionPart, type Step } from "@/lib/captions"
import { aspectOf } from "@/lib/aspect"
import { captionTargets, edit, editor, pick, showTab, sketch, timeline, useEditor } from "@/lib/editor"
import { clamp } from "@/lib/format"
import { cornerOf } from "@/lib/lettering"
import { useTimeValue, type PlayClock } from "@/lib/playback-clock"
import { FPS, type Look } from "@/lib/timeline"
import type { Video } from "@/lib/types"
import { toLine } from "./captions"

/** Pixels within which it clicks into the middle, and those a hand may shake. */
const REACH = 7, MOVED = 4
/** How many pictures are fetched before they are needed. */
const AHEAD = 8

/** Pictures that were fetched, so that a new word is there at once. */
const fetched = new Map<string, HTMLImageElement>()
function fetchPicture(url: string): HTMLImageElement {
  let i = fetched.get(url)
  if (i) return i
  if (fetched.size > 160) for (const old of [...fetched.keys()].slice(0, 80)) fetched.delete(old)
  i = new Image()
  i.src = url
  i.onerror = () => fetched.delete(url)
  fetched.set(url, i)
  return i
}
const isThere = (i: HTMLImageElement) => i.complete && i.naturalWidth > 0

const stepOf = (x: CaptionPart, picture: number) => indexOf(x.line.shown, picture, (s) => s[0], (s) => s[1])

export function Spoken({ p, L, clock, canWrite }: { p: Video; L: CaptionPart[]; clock: PlayClock; canWrite: boolean }) {
  const box = useRef<HTMLDivElement>(null), picked = useEditor((s) => s.picked), k = aspectOf(p), [guide, setGuide] = useState(false)
  const now = useTimeValue(clock, () => { const n = Math.floor(clock.t * FPS + 0.001), i = captionAt(L, n), x = L[i]; return x ? `${i} ${stepOf(x, n)}` : "" })
  const [i, j] = now.split(" ").map(Number), x = now ? L[i!] : undefined, step = x?.line.shown[j!]
  useEffect(() => { // what comes next
    const n = Math.floor(clock.t * FPS), first = x ? i! : L.findIndex((y) => y.start > n), next: [CaptionPart, Step][] = []
    for (let a = first; a >= 0 && a < L.length && next.length < AHEAD; a++) for (const s of L[a]!.line.shown) if (s[1] > n && next.length < AHEAD) next.push([L[a]!, s])
    next.forEach(([y, s]) => fetchPicture(stepPicture(p, y, s)))
  }, [now, L])

  const press = (e: Press, grip: "move" | "size" | "side") => {
    if (e.button || !canWrite || !x) return
    e.stopPropagation(); e.preventDefault()
    ;(document.activeElement as HTMLElement | null)?.blur()
    clock.a.pause()
    if (!editor().picked.includes(x.id)) pick([x.id])
    const r = box.current!.getBoundingClientRect(), x0 = x.x ?? 0.5, y0 = x.y ?? 0.5, t = x.text, cx = r.left + x0 * r.width, cy = r.top + y0 * r.height, a = new AbortController(), o = { signal: a.signal }
    // those that were put somewhere else, away from a face, stay there
    const beside = new Set(timeline()?.items.filter((y) => (y.x ?? 0.5) === x0 && (y.y ?? 0.5) === y0).map((y) => y.id))
    const all = captionTargets([x.id]), ids = grip === "move" ? all.filter((id) => beside.has(id)) : all
    let look: Look | null = null, moved = false
    addEventListener("pointermove", (m) => {
      const dx = m.clientX - e.clientX, dy = m.clientY - e.clientY
      if (!moved && Math.hypot(dx, dy) < MOVED) return
      moved = true
      if (grip === "move") {
        const to = x0 + dx / r.width, near = !(m.metaKey || m.ctrlKey) && Math.abs(to - 0.5) * r.width < REACH
        look = { x: near ? 0.5 : +clamp(to, 0, 1).toFixed(4), y: +clamp(y0 + dy / r.height, 0, 1).toFixed(4) }
        setGuide(near)
      } else if (grip === "size") look = { size: Math.round(clamp(t.size * (Math.hypot(m.clientX - cx, m.clientY - cy) / Math.max(8, Math.hypot(e.clientX - cx, e.clientY - cy))), 16, 600)) }
      else look = { width: +clamp((Math.abs(m.clientX - cx) * 2) / r.width, 0.1, 1).toFixed(3) }
      sketch(look, ids)
    }, o)
    const done = (keep: boolean) => { a.abort(); setGuide(false); if (!look) return; if (keep) void edit({ do: "set", ids, ...look }); else sketch(null) }
    addEventListener("pointerup", () => done(true), o)
    addEventListener("pointercancel", () => done(false), o)
    addEventListener("keydown", (q) => { if (q.key === "Escape") { q.stopPropagation(); q.preventDefault(); done(false) } }, { ...o, capture: true })
  }

  return <div className="heWords" ref={box}>
    {x && step && <Shown key={i} url={stepPicture(p, x, step)} x={x} words={step[2]} k={k} on={canWrite && picked.includes(x.id)} press={press} open={() => { if (canWrite) { showTab("captions"); toLine(x.id, x.start) } }} />}
    {guide && <i className="heMiddle" data-way="x" />}
  </div>
}

/** The picture before stays until the new one is there. */
function Shown({ url, x, words, k, on, press, open }: { url: string; x: CaptionPart; words: string; k: { w: number; h: number }; on: boolean; press: (e: Press, grip: "move" | "size" | "side") => void; open: () => void }) {
  const at = (u: string, i: HTMLImageElement) => ({ url: u, w: i.naturalWidth, h: i.naturalHeight, size: x.text.size }), own = fetchPicture(url), [late, setLate] = useState<ReturnType<typeof at> | null>(null)
  useLayoutEffect(() => {
    if (isThere(own)) return setLate(at(url, own))
    const f = () => setLate(at(url, own))
    own.addEventListener("load", f)
    return () => own.removeEventListener("load", f)
  }, [url])
  const pic = isThere(own) ? at(url, own) : late
  if (!pic) return null
  const by = x.text.size / pic.size, w = pic.w * by, h = pic.h * by, left = cornerOf(x.x ?? 0.5, k.w, w), top = cornerOf(x.y ?? 0.5, k.h, h)
  return <div className="heWord" data-id={x.id} data-on={on ? "" : undefined} style={{ left: `${(left / k.w) * 100}%`, top: `${(top / k.h) * 100}%`, width: `${(w / k.w) * 100}%`, height: `${(h / k.h) * 100}%` }} onPointerDown={(e) => press(e, "move")} onClick={(e) => e.stopPropagation()} onDoubleClick={(e) => { e.stopPropagation(); open() }}>
    <img src={pic.url} alt={words} draggable={false} />
    {on && <>{["nw", "ne", "sw", "se"].map((c) => <i key={c} data-corner={c} onPointerDown={(e) => press(e, "size")} />)}<i data-side="left" onPointerDown={(e) => press(e, "side")} /><i data-side="right" onPointerDown={(e) => press(e, "side")} /></>}
  </div>
}
