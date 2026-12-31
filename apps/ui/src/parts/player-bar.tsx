// Controls under the preview frame in Chat: seek, listen, and two ways to point at what needs fixing (a point on the image, or a time range)
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type PointerEvent, type RefObject } from "react"
import { clamp, mmss, precise } from "@/lib/format"
import { FPS } from "@/lib/timeline"
import { useTime, type PlayClock } from "@/lib/playback-clock"
import { shownView, useStore } from "@/lib/store"
import type { Note } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { Icon } from "./icon"
import { SHORT, type Range } from "./range"
import { FitButton, LightButton, StepButton, Volume, ZoomButton } from "./preview-tools"
import { PlayButton } from "./timeline"

const SPEEDS = [1, 1.25, 1.5, 2, 0.75]

export function PlayerBar({ D, scenes: C, dh, tm, only, setOnly, passage, setRange, ask, volume, setLarge, hidden }: {
  /** length in seconds */ D: number; /** where a scene starts, and its picture */ scenes: { a: number; picture?: string }[]; dh: PlayClock; tm: RefObject<HTMLSpanElement | null>; only: boolean; setOnly: (v: boolean) => void
  passage: Range | null; setRange: (d: Range | null) => void; ask: (x: number, y: number, n: Note) => void; volume: boolean; setLarge: (v: boolean) => void; hidden: boolean
}) {
  const r = useRef<HTMLDivElement>(null), bottom = useRef<HTMLElement>(null), drag = useRef<number | null>(null)
  const [speed, setSpeed] = useState(dh.chat.speed), [pickedD, setPickedD] = useState(false), [clear, setClear] = useState<number | null>(null), view = useStore(shownView)
  useEffect(() => { setPickedD(false) }, [view, only]) // one way of pointing at a time, and none that waits in the other view
  useEffect(() => { // Escape lets go of it
    if (!pickedD) return
    const f = (e: globalThis.KeyboardEvent) => { if (e.key === "Escape" && !document.querySelector("dialog[open]")) { e.preventDefault(); setPickedD(false) } }
    addEventListener("keydown", f, true); return () => removeEventListener("keydown", f, true)
  }, [pickedD])
  useLayoutEffect(() => {
    const play = (v: number) => { dh.a.defaultPlaybackRate = dh.a.playbackRate = v }
    dh.chat = { speed }
    if (view === "chat") play(speed)
    return () => play(1)
  }, [view, speed])
  useEffect(() => () => { if (drag.current !== null) dh.drag = false }, [])
  useTime(dh, () => { bottom.current?.style.setProperty("--p", String(dh.t / dh.D || 0)); r.current?.setAttribute("aria-valuenow", dh.t.toFixed(1)); r.current?.setAttribute("aria-valuetext", precise(Math.floor(dh.t * FPS + 0.001) / FPS)) })
  const pc = (t: number) => `${(t / D) * 100}%`
  const at = (e: PointerEvent) => { const b = r.current!.getBoundingClientRect(); return (Math.min(Math.floor((clamp((e.clientX - b.left) / b.width, 0, 1) * D) * FPS + 0.001), Math.ceil(D * FPS - 0.01) - 1) + 0.02) / FPS } // always at the start of a picture
  const interval = (a: number, b: number): Range => ({ a: +Math.min(a, b).toFixed(2), b: +Math.max(a, b).toFixed(2) })
  const lying = (e: PointerEvent) => {
    if (e.button) return
    e.currentTarget.setPointerCapture(e.pointerId)
    drag.current = at(e)
    if (pickedD) { dh.a.pause(); setRange(null) } else dh.drag = true
    dh.mentions(drag.current)
  }
  const go = (e: PointerEvent) => {
    const t = at(e)
    if (e.pointerType !== "touch") setClear(t)
    if (drag.current === null) return
    dh.mentions(t)
    if (pickedD && Math.abs(t - drag.current) > SHORT) setRange(interval(drag.current, t))
  }
  const drop_at = (e: PointerEvent) => {
    const started = drag.current
    if (started === null) return
    drag.current = null; dh.drag = false
    const t = at(e)
    if (!pickedD || Math.abs(t - started) <= SHORT) return
    const d = interval(started, t)
    setRange(d); setPickedD(false); setClear(null); ask(e.clientX - 140, e.clientY - 130, { ...d, text: "" })
  }
  const shortcut = (e: KeyboardEvent) => {
    const b = { ArrowRight: 1, ArrowLeft: -1 }[e.key]
    if (b) dh.mentions(dh.t + b * (e.shiftKey ? 5 : 1)); else if (e.key === "Home") dh.mentions(0); else if (e.key === "End") dh.mentions(D); else return
    e.preventDefault()
  }
  const changeSpeed = () => { const v = SPEEDS[(SPEEDS.indexOf(speed) + 1) % SPEEDS.length]!; setSpeed(v) }
  const clearScene = clear === null ? null : C.findLast((c) => clear >= c.a) ?? C[0]
  return (
    <div className="dialogSm tx_" hidden={hidden} data-choices={pickedD ? "" : undefined}>
      <div className="scrubber_" ref={r} role="slider" tabIndex={0} aria-label={$t`Scrub video`} aria-valuemin={0} aria-valuemax={+D.toFixed(1)} onPointerDown={lying} onPointerMove={go} onPointerUp={drop_at} onPointerCancel={() => { drag.current = null; dh.drag = false }} onPointerLeave={() => setClear(null)} onKeyDown={shortcut}>
        <i className="ray_" ref={bottom}>{C.slice(1).map((c) => <b key={c.a} style={{ left: pc(c.a) }} />)}{passage && <em style={{ left: pc(passage.a), width: pc(passage.b - passage.a) }} />}<u /></i>
        {clear !== null && <span className="scrubHint_" style={{ left: `clamp(56px, ${pc(clear)}, calc(100% - 56px))` }}>{clearScene?.picture && <img src={clearScene.picture} alt="" />}<time>{precise(Math.floor(clear * FPS + 0.001) / FPS)}</time></span>}
      </div>
      <div className="hx_">
        <StepButton clock={dh} by={-1} /><PlayButton dh={dh} shortcut={$t`Space`} /><StepButton clock={dh} by={1} /><span className="number tm" ref={tm} /><i className="spacer_" />
        <Volume />
        <button type="button" aria-pressed={volume} aria-label={volume ? $t`Exit full view` : $t`Full view`} data-tip={volume ? $t`Exit full view` : $t`Full view`} data-shortcut={volume ? "Esc" : "F"} onClick={() => setLarge(!volume)}><Icon n={volume ? "shrink" : "volume"} /></button>
      </div>
      <div className="hx_ txh_">
        <button type="button" className="txn_" aria-pressed={pickedD} onClick={() => { setOnly(false); if (passage) setRange(null); setPickedD(!pickedD) }}><Icon n="passage" /><span>{pickedD ? $t`Drag on the bar` : $t`Select range`}</span></button>
        <i className="spacer_" />
        <button type="button" className="speedBtn_" aria-label={$t`Speed ${speed}x`} data-tip={$t`Playback speed`} onClick={changeSpeed}>{speed}x</button>
        <LightButton /><ZoomButton /><FitButton />
        <button type="button" className="txn_ txg_" aria-pressed={only} data-tip={only ? undefined : $t`Click the spot to change`} data-shortcut={only ? undefined : "C"} onClick={() => { setPickedD(false); setOnly(!only) }}><Icon n={only ? "only" : "plus"} /><span>{only ? $t`Click the video` : $t`Comment here`}</span></button>
      </div>
    </div>
  )
}
