// Times that can be read and typed. A typed one lands on the nearest picture and then shows the time of that picture
import { useRef, useState } from "react"
import { readTime } from "@/lib/format"
import { setDigits } from "@/lib/motion"
import { useTime, type PlayClock } from "@/lib/playback-clock"
import { FPS, stamp } from "@/lib/timeline"
import { $t } from "@/lib/i18n"

/** at: in pictures. */
export function TimeField({ at, name, change, autoFocus, done }: { at: number; name: string; change: (picture: number) => void; autoFocus?: boolean; done?: () => void }) {
  const [own, show] = useState<string | null>(null), typed = useRef<string | null>(null), out = useRef(false), setOwn = (s: string | null) => { typed.current = s; show(s) }
  const end = (keep: boolean) => {
    if (out.current) return
    const s = keep && typed.current !== null ? readTime(typed.current) : null
    setOwn(null)
    if (s !== null && Math.round(s * FPS) !== at) change(Math.round(s * FPS))
    if (done) { out.current = true; done() }
  }
  return <input className="heClock" inputMode="decimal" spellCheck={false} aria-label={name} autoFocus={autoFocus} value={own ?? stamp(at)} onChange={(e) => setOwn(e.target.value)} onFocus={(e) => e.currentTarget.select()} onBlur={() => end(true)}
    onKeyDown={(e) => { if (e.key !== "Enter" && e.key !== "Escape") return; e.preventDefault(); e.stopPropagation(); end(e.key === "Enter"); if (!done) e.currentTarget.blur() }} />
}

/** Where the playhead is, and how long the video is. A click on the first lets one type where to go. */
export function Now({ clock, total, seek }: { clock: PlayClock; total: number; seek: (picture: number) => void }) {
  const now = useRef<HTMLElement>(null), [typing, setTyping] = useState(false), at = () => Math.floor(clock.t * FPS + 0.001)
  useTime(clock, () => setDigits(now.current, stamp(at()), 0))
  return <span className="heTime">
    {typing ? <TimeField autoFocus at={at()} name={$t`Go to a time`} change={seek} done={() => setTyping(false)} />
      : <button type="button" data-tip={$t`Type a time to go there`} disabled={!total} onClick={() => { clock.a.pause(); setTyping(true) }}><b ref={now} /></button>}
    <small>{stamp(total)}</small>
  </span>
}
