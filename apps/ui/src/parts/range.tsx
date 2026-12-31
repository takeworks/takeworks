// Select a segment from A to B on the timeline: the segment body sits on the ruler to drag it, two handles drag each end, and the command bar sits above the timeline.
import type { KeyboardEvent, PointerEvent } from "react"
import { clamp, precise } from "@/lib/format"
import type { PlayClock } from "@/lib/playback-clock"
import { useTimeValue } from "@/lib/playback-clock"
import { Icon } from "./icon"
import { $t } from "@/lib/i18n"

export interface Range { a: number; b: number }
export const SHORT = 0.3 // shortest segment, in seconds
export const timeFine = precise
const whole = (t: number) => +t.toFixed(2)
export type Head = "a" | "b" | "ca"
/** Move one end, or the whole segment. The two ends cannot cross each other. */
export function change(d: Range, head: Head, t: number, D: number): Range {
  if (head === "a") return { a: whole(clamp(t, 0, d.b - SHORT)), b: d.b }
  if (head === "b") return { a: d.a, b: whole(clamp(t, d.a + SHORT, D)) }
  const n = d.b - d.a, a = clamp(t, 0, D - n)
  return { a: whole(a), b: whole(a + n) }
}

export function RangeArea({ d, D, pc, lying, patch, edit }: { d: Range; D: number; pc: (t: number) => string; lying: (e: PointerEvent, head: Head) => void; patch: (d: Range | null, view?: number) => void; edit: () => void }) {
  const shortcut = (head: Head) => (e: KeyboardEvent) => {
    const b = { ArrowRight: 0.1, ArrowLeft: -0.1 }[e.key], origin = head === "b" ? d.b : d.a
    if (b) { const m = change(d, head, origin + b * (e.shiftKey ? 10 : 1), D); patch(m, head === "b" ? m.b : m.a) }
    else if (e.key === "Enter") edit(); else if (e.key === "Escape") patch(null); else return
    e.preventDefault(); e.stopPropagation()
  }
  const hand = (head: "a" | "b") => <i className={`grip ${head}`} role="slider" tabIndex={0} aria-label={head === "a" ? $t`Range start` : $t`Range end`} aria-valuemin={0} aria-valuemax={Math.round(D)} aria-valuenow={whole(d[head])} aria-valuetext={timeFine(d[head])}
    onPointerDown={(e) => lying(e, head)} onKeyDown={shortcut(head)} />
  return <div className="sel" style={{ left: pc(d.a), width: pc(d.b - d.a) }}>
    <i className="rangeBody" onPointerDown={(e) => lying(e, "ca")} />{hand("a")}{hand("b")}
  </div>
}

export function RangeBar({ d, dh, loop, transcribe, edit, discard }: { d: Range; dh: PlayClock; loop: boolean; transcribe: () => void; /** left out when nobody can be asked */ edit?: () => void; discard: () => void }) {
  const current = useTimeValue(dh, (x) => x.current) && loop
  return <div className="td" role="group" aria-label={$t`Selected range`}>
    <span className="tdg">{$t`${timeFine(d.a)} to ${timeFine(d.b)}`}<small>{timeFine(d.b - d.a)}</small></span>
    <button className="sub sm" aria-pressed={current} onClick={transcribe}>{current ? $t`Stop` : $t`Loop`}</button>
    {edit && <button className="primary sm" onClick={edit}>{$t`Edit this range`}</button>}
    <button className="gh sq sm" aria-label={$t`Clear range`} data-tip={$t`Clear`} data-shortcut="Esc" onClick={discard}><Icon n="x" /></button>
  </div>
}
