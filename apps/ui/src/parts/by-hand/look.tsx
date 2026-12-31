// How the selected items look and sound. A slider is one change, made when the hand lets go
import { useEffect, useRef, useState, type ReactNode } from "react"
import { edit, retry, set, sketch } from "@/lib/editor"
import { decimal } from "@/lib/format"
import type { PlayClock } from "@/lib/playback-clock"
import type { Scene, Video } from "@/lib/types"
import { FPS, hasSpeed, isPageMusic, moving, nameOf, stamp, trimmed, type Placed } from "@/lib/timeline"
import { $t } from "@/lib/i18n"
import { Group } from "./group"
import { Movement, PointButton, ValueSlider } from "./movement"
import { PictureLook } from "./picture-look"
import { isLocked, lockScene } from "./scenes"
import { SpeedPanel } from "./speed"
import { canCross, TransitionPanel } from "./transition"
import { TimeField } from "./time-field"
import { ObjectLook } from "./object-look"
import { kindOf } from "./tracks"
import { TextLook } from "./text-look"
import { canClearVoice, ClearVoiceControl, clearVoiceLabel } from "./voice"

export function Slider({ name, v, min = 0, max, step, text, change, live, point }: { /** a button next to the value */ point?: ReactNode; name: string; v: number; min?: number; max: number; step: number; /** what it would be, while the hand holds it */ live?: (v: number) => void; text: (v: number) => string; change: (v: number) => void }) {
  // what is seen while the hand holds it changes `v` too, so the value from before is kept to compare with
  const [own, setOwn] = useState<number | null>(null), now = Math.min(max, own ?? v), hand = useRef<{ before: number; now: number } | null>(null)
  useEffect(() => { if (!hand.current) setOwn(null) }, [v])
  const pull = (n: number) => { hand.current = { before: hand.current?.before ?? v, now: n }; setOwn(n); live?.(n) }
  const done = () => {
    const h = hand.current
    if (!h) return
    hand.current = null
    if (h.now !== h.before) return change(h.now)
    setOwn(null)
    if (live) sketch(null)
  }
  return <label className="heSlide"><span>{name}</span><output>{text(now)}</output>{point}
    <input type="range" aria-label={name} min={min} max={max} step={step} value={now} aria-valuetext={text(now)} style={{ "--v": `${((now - min) / (max - min)) * 100}%` } as React.CSSProperties} onChange={(e) => pull(+e.currentTarget.value)} onPointerUp={done} onKeyUp={done} onBlur={done} />
  </label>
}

/** Start and length, for the keyboard. What is on the video track starts where the item before it ends. */
function Times({ x }: { x: Placed }) {
  return <div className="heTimes">
    <label className="heLength"><span>{$t`Starts at`}</span>{x.track === "main" ? <output data-tip={$t`Starts where the one before it ends`}>{stamp(x.start)}</output> : <TimeField at={x.start} name={$t`Starts at`} change={(n) => void edit({ do: "move", id: x.id, start: n })} />}</label>
    <label className="heLength"><span>{$t`Length`}</span><TimeField at={x.length} name={$t`Length`} change={(n) => { if (n > 0) void edit({ do: "trim", id: x.id, from: x.from, length: trimmed(x, "end", n - x.length).length }) }} /></label>
  </div>
}

/** Keeps the agent away from a scene. */
function Lock({ p, scene }: { p: Video; scene: Scene }) {
  const now = isLocked(p, scene), [own, setOwn] = useState<boolean | null>(null)
  useEffect(() => setOwn(null), [now])
  return <label className="heMute"><input type="checkbox" checked={own ?? now} disabled={own !== null} onChange={async (e) => { const v = e.target.checked; setOwn(v); if (!(await lockScene(p, scene, v))) setOwn(null) }} /><span>{$t`Lock it so the agent can't change it`}</span></label>
}

export function LookPanel({ L, main, p, clock, scene, picture }: { /** the picture of a scene */ picture?: string; clock: PlayClock; L: Placed[]; /** the whole video track */ main: Placed[]; p: Video; /** the scene an agent drew that this is */ scene?: Scene }) {
  const x = L[0]
  if (!x) return <p className="heNone">{$t`Select something on the timeline to change how it looks and sounds.`}</p>
  const one = L.length === 1, sound = L.filter((y) => y.file.sound), s = sound[0], pictures = L.filter((y) => y.file.kind === "video" || y.file.kind === "image"), drawn = one && x.file.kind === "scene", gone = drawn && x.file.copy === "failed", still = one ? x.length - moving(x) : 0, longest = Math.min(5 * FPS, ...sound.map((y) => y.length)), seconds = (n: number) => `${decimal(n / FPS)} s`
  return <div className="heLook" key={L.map((y) => y.id).join()}>
    <header><b title={one ? x.file.name : undefined}>{one ? nameOf(x.file) : $t`${L.length} parts selected`}</b><small>{one ? drawn ? $t`Scene` : kindOf(x) : $t`Changes apply to all of them`}</small></header>
    {gone && <div className="heFail"><p>{$t`The agent changed the video and this scene is no longer in it. Remove it from the timeline.`}</p></div>}
    {one && !drawn && x.file.copy === "failed" && <div className="heFail"><p>{x.file.problem || $t`This file could not be read.`}</p><button type="button" className="sub sm" onClick={() => void retry(x.file.id)}>{$t`Try again`}</button></div>}
    {one && x.file.copy === "running" && <p className="heFail">{$t`Preparing ${Math.round(x.file.progress * 100)}% of about ${mb(x.file.bytes)}. You can already edit it.`}</p>}
    {x.locked && <p className="heHint">{$t`This row is locked. Unlock it at its head on the timeline to change it.`}</p>}
    {L.every((y) => y.text) && <TextLook p={p} L={L} />}
    {L.every((y) => y.shape) && <ObjectLook L={L} />}
    {one && <Times key={x.id} x={x} />}
    {L.every((y) => hasSpeed(y) && y.file.copy !== "failed") && <SpeedPanel L={L} />}
    {!gone && L.every(canCross) && <TransitionPanel L={L} p={p} main={main} />}
    {still > 0 && <div className="heFail"><p>{$t`This is longer than the scene, so its last picture is held for ${decimal(still / FPS)} seconds.`}</p><button type="button" className="sub sm" onClick={() => void edit({ do: "trim", id: x.id, from: x.from, length: moving(x) })}>{$t`End with the scene`}</button></div>}
    {drawn && !gone && <p className="heHint">{$t`Click something in the picture to change its text, color, size or place.`}</p>}
    {scene && !gone && <Lock key={scene.name} p={p} scene={scene} />}
    {!gone && L.every((y) => y.track === "main" || y.track === "layer") && <Movement L={L} p={p} clock={clock} />}
    {!gone && (L.every((y) => y.track === "main") || L.every((y) => y.track === "layer" && !!y.media)) && <PictureLook L={L} clock={clock} picture={picture} />}
    {s ? <Group id="sound" name={$t`Sound`} value={s.muted ? $t`Muted` : s.keys?.volume ? $t`Volume with points` : [s.volume !== 1 && `${Math.round(s.volume * 100)}%`, s.fade_in > 0 && $t`Fade in`, s.fade_out > 0 && $t`Fade out`, s.steps_back && $t`Quieter under speech`, s.clear_voice && s.clear_voice !== "off" && `${$t`Clearer voice`} (${clearVoiceLabel(s.clear_voice)})`].filter(Boolean).join(", ")} reset={() => edit({ do: "set", ids: sound.map((y) => y.id), volume: 1, muted: false, fade_in: 0, fade_out: 0, steps_back: false, clear_voice: "off" })}>
      <ValueSlider L={sound} of="volume" name={$t`Volume`} clock={clock} by={100} min={0} max={200} step={5} text={(v) => `${Math.round(v)}%`} point={sound.length === 1 && one && <PointButton x={s} of={["volume"]} name={$t`Volume`} clock={clock} />} />
      <label className="heMute"><input type="checkbox" checked={s.muted} onChange={(e) => void set({ muted: e.target.checked })} />{$t`Mute`}</label>
      {sound.every((y) => canClearVoice(y.file)) && <ClearVoiceControl L={sound} p={p} />}
      {sound.every((y) => y.file.kind !== "scene" && !isPageMusic(y.file)) && <label className="heMute"><input type="checkbox" checked={!!s.steps_back} onChange={(e) => void set({ steps_back: e.target.checked })} />{$t`Quieter while somebody speaks`}</label>}
      <Slider name={$t`Fade in`} v={s.fade_in} max={longest} step={3} text={seconds} change={(v) => void set({ fade_in: v })} />
      <Slider name={$t`Fade out`} v={s.fade_out} max={longest} step={3} text={seconds} change={(v) => void set({ fade_out: v })} />
    </Group> : pictures.some((y) => y.file.kind === "video") && <p className="heHint">{$t`This clip has no sound.`}</p>}
  </div>
}
export const mb = (bytes: number) => (bytes >= 1e9 ? `${decimal(bytes / 1e9)} GB` : `${Math.max(1, Math.round(bytes / 1e6))} MB`)
