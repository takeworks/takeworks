// The points of an item on the timeline. One can be pulled to another moment, a click goes there
import { useState, type PointerEvent as Press } from "react"
import { clamp } from "@/lib/format"
import type { PlayClock } from "@/lib/playback-clock"
import { FPS, stamp, type Placed } from "@/lib/timeline"
import { $t } from "@/lib/i18n"

/** Pixels that two points are away from each other at least, those within which one clicks onto the playhead, and those a hand may shake. */
const APART = 7, REACH = 6, MOVED = 3

export function Points({ x, list, zoom, clock, canMove, isLow, move }: { x: Pick<Placed, "start" | "end">; list: { at: number }[]; zoom: number; clock: PlayClock; canMove: boolean; /** its row is so low that they would cover its words */ isLow?: boolean; move: (at: number, to: number) => unknown }) {
  const [held, setHeld] = useState<{ at: number; to: number } | null>(null)
  if (!list.length || (isLow && !canMove) || (x.end - x.start) * zoom < 16) return null
  const go = (n: number) => { clock.a.pause(); clock.mentions((n + 0.02) / FPS) }
  const press = (e: Press, at: number) => {
    if (e.button) return
    e.stopPropagation(); e.preventDefault()
    const a = new AbortController(), o = { signal: a.signal }, x0 = e.clientX, now = Math.floor(clock.t * FPS + 0.001)
    let to = at, moved = false
    addEventListener("pointermove", (m) => {
      if (!moved && Math.abs(m.clientX - x0) < MOVED) return
      moved = true
      const n = at + (m.clientX - x0) / zoom, near = !(m.metaKey || m.ctrlKey) && Math.abs(n - now) * zoom < REACH
      to = clamp(near ? now : Math.round(n), x.start, x.end - 1)
      setHeld({ at, to })
    }, o)
    const done = (keep: boolean) => {
      a.abort()
      if (!moved) return keep && go(at)
      if (keep && to !== at) void Promise.resolve(move(at, to)).finally(() => setHeld(null)); else setHeld(null)
    }
    addEventListener("pointerup", () => done(true), o)
    addEventListener("pointercancel", () => done(false), o)
    addEventListener("keydown", (k) => { if (k.key === "Escape") { k.preventDefault(); k.stopPropagation(); done(false) } }, { ...o, capture: true })
  }
  let last = -Infinity
  const seen = list.filter((k) => { const px = k.at * zoom; if (k.at !== held?.at && px - last < APART) return false; last = px; return true })
  return <div className="hePoints" data-free={canMove ? "" : undefined} data-low={isLow ? "" : undefined}>
    {seen.map((k) => { const at = held?.at === k.at ? held.to : k.at; return <button type="button" tabIndex={-1} key={k.at} style={{ left: (at - x.start + 0.5) * zoom }} aria-label={$t`Point at ${stamp(at)}`} data-tip={held ? undefined : $t`Point at ${stamp(at)}`} onPointerDown={(e) => press(e, k.at)}><i /></button> })}
  </div>
}
