// Which part of a clip or a photo is seen. All of it is shown while its frame is pulled. When it fills the video, the frame
// keeps the shape of the video, so what is chosen is what is seen
import { useEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent as Press } from "react"
import { aspectOf } from "@/lib/aspect"
import { edit, setEditor } from "@/lib/editor"
import { clamp } from "@/lib/format"
import { fillPart, sizeOf, UNCUT, type Crop } from "@/lib/look"
import { useTimeValue, type PlayClock } from "@/lib/playback-clock"
import { FPS, type Placed } from "@/lib/timeline"
import type { Video } from "@/lib/types"
import { $t } from "@/lib/i18n"

/** The least of a side a hand can leave. */
const LEAST = 0.1
/** With the arrow keys, as a part of the picture. */
const STEP = 0.005
const GRIPS = [[-1, -1], [0, -1], [1, -1], [1, 0], [1, 1], [0, 1], [-1, 1], [-1, 0]] as const
interface Part { left: number; top: number; w: number; h: number }

/** All of it, just as the file is, but in its colours. */
export const asWhole = (x: Placed): Placed => ({ ...x, crop: UNCUT, fit: "fit", x: 0.5, y: 0.5, scale: 1, rotation: 0, opacity: 1, round: 0, behind: undefined, keys: undefined, held: undefined })

export const stopCropping = () => setEditor({ cropping: null })

export function CropFrame({ p, x, clock }: { p: Video; x?: Placed; clock: PlayClock }) {
  const box = useRef<HTMLDivElement>(null), k = aspectOf(p), [held, setHeld] = useState<Part | null>(null), pulls = useRef(false), isThere = useTimeValue(clock, () => { const n = Math.floor(clock.t * FPS + 0.001); return !!x && !clock.current && n >= x.start && n < x.end })
  useEffect(() => { if (!isThere) stopCropping() }, [isThere])
  useEffect(() => { box.current?.focus({ preventScroll: true }) }, [])
  useEffect(() => { // Escape gives a pull back, or ends it
    const f = (e: globalThis.KeyboardEvent) => { if (pulls.current || (e.key !== "Escape" && e.key !== "Enter") || (e.target as Element).closest("input,textarea,button")) return; e.preventDefault(); e.stopPropagation(); stopCropping() }
    addEventListener("keydown", f, true)
    return () => removeEventListener("keydown", f, true)
  }, [])
  if (!x || !x.file.w || !x.file.h) return null
  const size = sizeOf(asWhole(x), k), fills = x.fit === "fill", c = x.crop ?? UNCUT, now: Part = held ?? (fills ? fillPart(x, k) : { left: c.left, top: c.top, w: 1 - c.left - c.right, h: 1 - c.top - c.bottom })
  /** The height that goes with a width, both as parts of the file, when the shape has to stay. */
  const shape = (x.file.w / x.file.h) / (k.w / k.h)
  const save = (t: Part) => { const part = (n: number) => +Math.max(0, n).toFixed(5), crop: Crop = { left: part(t.left), top: part(t.top), right: part(1 - t.left - t.w), bottom: part(1 - t.top - t.h) }; return edit({ do: "set", ids: [x.id], crop }) }
  // a mirrored picture is pulled the way it is seen
  const sx = x.mirror_x ? -1 : 1, sy = x.mirror_y ? -1 : 1
  const press = (gx: number, gy: number) => (e: Press) => {
    if (e.button) return
    e.preventDefault(); e.stopPropagation()
    const a = new AbortController(), o = { signal: a.signal }, r = box.current!.getBoundingClientRect(), from = now, X = e.clientX, Y = e.clientY, fx = gx * sx, fy = gy * sy
    let to = from
    pulls.current = true
    addEventListener("pointermove", (m) => {
      const dx = ((m.clientX - X) / r.width) * sx, dy = ((m.clientY - Y) / r.height) * sy, right = from.left + from.w, bottom = from.top + from.h
      if (!gx && !gy) to = { ...from, left: clamp(from.left + dx, 0, 1 - from.w), top: clamp(from.top + dy, 0, 1 - from.h) }
      else if (fills || (m.shiftKey && gx && gy)) { // the corner on the other side stays, and the shape too
        const ratio = fills ? shape : from.h / from.w, wide = fx > 0 ? 1 - from.left : right, tall = fy > 0 ? 1 - from.top : bottom, least = Math.max(LEAST, LEAST / ratio), byX = dx * fx, byY = (dy * fy) / ratio // whichever the hand moved further
        const w = clamp(from.w + (Math.abs(byX) > Math.abs(byY) ? byX : byY), Math.min(least, from.w), Math.min(wide, tall / ratio)), h = w * ratio
        to = { left: fx > 0 ? from.left : right - w, top: fy > 0 ? from.top : bottom - h, w, h }
      } else {
        const left = fx < 0 ? clamp(from.left + dx, 0, right - LEAST) : from.left, top = fy < 0 ? clamp(from.top + dy, 0, bottom - LEAST) : from.top
        to = { left, top, w: (fx > 0 ? clamp(right + dx, left + LEAST, 1) : right) - left, h: (fy > 0 ? clamp(bottom + dy, top + LEAST, 1) : bottom) - top }
      }
      setHeld(to)
    }, o)
    const done = (keep: boolean) => { a.abort(); pulls.current = false; if (keep && to !== from) void save(to).finally(() => setHeld(null)); else setHeld(null) }
    addEventListener("pointerup", () => done(true), o)
    addEventListener("pointercancel", () => done(false), o)
    addEventListener("keydown", (m) => { if (m.key === "Escape") { m.preventDefault(); m.stopPropagation(); done(false) } }, { ...o, capture: true })
  }
  const arrow = (e: KeyboardEvent) => {
    const way = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key], by = e.shiftKey ? STEP * 10 : STEP
    if (!way || e.metaKey || e.ctrlKey || e.altKey) return
    e.preventDefault(); e.stopPropagation()
    void save({ ...now, left: clamp(now.left + way[0]! * sx * by, 0, 1 - now.w), top: clamp(now.top + way[1]! * sy * by, 0, 1 - now.h) })
  }
  const percent = (n: number) => `${n * 100}%`, left = x.mirror_x ? 1 - now.left - now.w : now.left, top = x.mirror_y ? 1 - now.top - now.h : now.top
  const at: CSSProperties = { left: percent(left), top: percent(top), width: percent(now.w), height: percent(now.h) }
  return <div className="heGrips heCrop" onPointerDown={(e) => { if (!e.button) stopCropping() }}>
    <div ref={box} tabIndex={0} role="group" aria-label={$t`The part of the picture that is seen. Arrow keys move it, Enter is done`} onKeyDown={arrow} style={{ width: percent(size.w / k.w), height: percent(size.h / k.h) }}>
      <div className="heShade"><i style={at} /></div>
      <div className="heCut" style={at} onPointerDown={press(0, 0)}>
        {GRIPS.filter(([a, b]) => !fills || (a && b)).map(([a, b]) => <i key={`${a}${b}`} data-way={a && b ? undefined : a ? "x" : "y"} style={{ left: percent((a + 1) / 2), top: percent((b + 1) / 2), cursor: a && b ? (a === b ? "nwse-resize" : "nesw-resize") : a ? "ew-resize" : "ns-resize" }} onPointerDown={press(a, b)} />)}
      </div>
    </div>
  </div>
}
