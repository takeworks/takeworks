// A stretch of the video from A to B, in pictures: to hear it again and again, or to say what should change there
import { useEffect, useRef, useState } from "react"
import { useTime, type PlayClock } from "@/lib/playback-clock"
import { FPS, type Placed } from "@/lib/timeline"

export interface Stretch { a: number; b: number }
/** The shortest one, in pictures. */
export const LEAST = 9
export const fitted = (a: number, b: number, total: number): Stretch | null => {
  if (total < LEAST) return null
  const from = Math.max(0, Math.min(Math.min(a, b), total - LEAST))
  return { a: from, b: Math.min(total, Math.max(a, b, from + LEAST)) }
}

/** The stretch of each video, for when it is opened again. */
const left = new Map<string, Stretch>()

export function useStretch(id: string, clock: PlayClock, L: Placed[], total: number, at: () => number, seek: (n: number) => void) {
  const [range, setRange] = useState<Stretch | null>(() => { const r = left.get(id); return r ? fitted(r.a, r.b, total) : null }), [looping, setLooping] = useState(false), loop = useRef(false)
  const turn = (v: boolean) => { loop.current = v; setLooping(v) }, set = (r: Stretch | null) => { if (!r) turn(false); if (r) left.set(id, r); else left.delete(id); setRange(r) }
  const under = (n: number) => L.find((x) => x.track === "main" && n >= x.start && n < x.end)
  useEffect(() => { if (range && range.b > total) set(fitted(range.a, total, total)) }, [total])
  useTime(clock, () => { if (loop.current && range && clock.current && clock.t * FPS >= range.b - 0.6) { if (clock.t * FPS < range.b + 12) seek(range.a); else turn(false) } })
  return {
    range, looping, set,
    /** Plays on, not again and again. */
    once: () => turn(false),
    /** From here on, to the end that was set or the end of the item. */
    from: () => { const n = at(); set(range && range.b - n >= LEAST ? { a: n, b: range.b } : fitted(n, under(n)?.end ?? total, total)) },
    /** Up to here. */
    to: () => { const n = at(); set(range && n - range.a >= LEAST ? { a: range.a, b: n } : n < LEAST ? fitted(0, LEAST, total) : { a: Math.min(under(n)?.start ?? 0, n - LEAST), b: n }) },
    /** The item under the playhead. */
    here: () => { const x = under(at()); set(fitted(x?.start ?? 0, x?.end ?? total, total)) },
    play: () => { if (!range) return; if (clock.current && looping) { turn(false); return clock.a.pause() } turn(true); seek(range.a); clock.running() },
  }
}
