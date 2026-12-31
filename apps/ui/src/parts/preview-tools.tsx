// Buttons of the preview, the same in Chat and in Studio: picture by picture, how loud, how light, how close
import { useEffect, useRef, type ComponentProps, type CSSProperties, type PointerEvent } from "react"
import { Menu, type MenuItem } from "@/components/ui/knowns/menu"
import { fitPreview, setVolume, toggleLight, toggleSound, usePreview, wantLight, watchFingers, zoomTo } from "@/lib/preview"
import { FPS } from "@/lib/timeline"
import type { PlayClock } from "@/lib/playback-clock"
import { useStore } from "@/lib/store"
import { $t } from "@/lib/i18n"
import { Icon } from "./icon"

/** The picture that is seen, and the way to another one. A little after its start, so that no rounding shows the one before. */
export const pictureOf = (c: PlayClock) => Math.floor(c.t * FPS + 0.001)
export const showPicture = (c: PlayClock, n: number) => c.mentions((Math.max(0, n) + 0.02) / FPS)
export const stepPicture = (c: PlayClock, by: number) => { c.a.pause(); showPicture(c, Math.min(pictureOf(c) + by, Math.ceil(c.D * FPS - 0.01) - 1)) }

/** One picture back or on. Held down it goes on by itself. */
export function StepButton({ clock, by, disabled, c = "" }: { clock: PlayClock; by: 1 | -1; disabled?: boolean; c?: string }) {
  const timer = useRef(0), held = useRef(false), name = by > 0 ? $t`Next frame` : $t`Previous frame`, stop = () => clearTimeout(timer.current)
  useEffect(() => stop, [])
  const down = (e: PointerEvent<HTMLButtonElement>) => {
    if (e.button) return
    e.currentTarget.setPointerCapture(e.pointerId)
    held.current = false
    const again = () => { held.current = true; stepPicture(clock, by); timer.current = window.setTimeout(again, 90) }
    timer.current = window.setTimeout(again, 380)
  }
  return <button type="button" className={`stepBtn_ ${c}`} data-tip={name} data-shortcut={by > 0 ? "→" : "←"} aria-label={name} disabled={disabled} onPointerDown={down} onPointerUp={stop} onPointerCancel={stop} onLostPointerCapture={stop} onClick={() => { if (!held.current) stepPicture(clock, by); held.current = false }}><Icon n={by > 0 ? "frameNext" : "framePrevious"} /></button>
}

export function Volume({ c = "" }: { c?: string }) {
  const volume = usePreview((s) => s.volume), muted = usePreview((s) => s.muted), v = muted ? 0 : Math.round(volume * 100), name = muted ? $t`Unmute` : $t`Mute`
  return <span className="volume_">
    <button type="button" className={c} aria-pressed={muted} aria-label={name} data-tip={name} onClick={toggleSound}><Icon n={muted ? "mute" : "stream0"} /></button>
    <input type="range" className="heZoom" min={0} max={100} value={v} aria-label={$t`Volume`} aria-valuetext={`${v}%`} style={{ "--v": `${v}%` } as CSSProperties} onChange={(e) => setVolume(+e.currentTarget.value / 100)} onPointerUp={(e) => e.currentTarget.blur()} />
  </span>
}

export function LightButton({ c = "" }: { c?: string }) {
  const on = usePreview((s) => s.light), id = useStore((s) => s.id), ready = useStore((s) => (s.p?.timeline?.media ?? []).filter((m) => m.kind === "video" && m.copy === "ready").length)
  useEffect(() => { if (on && id && ready) void wantLight(id) }, [on, id, ready])
  return <button type="button" className={c} aria-pressed={on} aria-label={$t`Lighter preview`} data-tip={on ? $t`Lighter preview is on. The export stays sharp` : $t`Lighter preview, for smoother playback. The export stays sharp`} onClick={toggleLight}><Icon n="speed" /></button>
}

const ZOOMS = [0.5, 1, 1.5, 2, 3, 4]
export function ZoomButton({ c = "" }: { c?: string }) {
  const zoom = usePreview((s) => s.zoom), now = Math.round(zoom * 100), items: MenuItem[] = ZOOMS.map((z) => ({ id: String(z), label: z === 1 ? $t`Fit` : `${z * 100}%`, kind: "radio", checked: now === z * 100 }))
  return <Menu aria-label={$t`Zoom of the picture`} align="end" width={140} items={items} onSelect={(i) => (i.id === "1" ? fitPreview() : zoomTo(+i.id))} trigger={
    <button type="button" className={`zoomBtn_ ${c}`} aria-label={$t`Zoom of the picture: ${now === 100 ? $t`Fit` : `${now}%`}`} data-tip={$t`Zoom of the picture. Pinch or scroll with ⌘ or Ctrl, then drag to move it`}>{now === 100 ? $t`Fit` : `${now}%`}</button>} />
}
/** Back to all of it, next to the zoom while it is not. */
export function FitButton({ c = "" }: { c?: string }) {
  return usePreview((s) => s.zoom !== 1) ? <button type="button" className={c} aria-label={$t`Fit to the window`} data-tip={$t`Fit to the window`} onClick={fitPreview}><Icon n="fit" /></button> : null
}

/** The box around the picture. In it the picture can be zoomed and moved. `of`: another one starts at its whole size. */
export function ZoomBox({ of, ref, ...more }: { of: string } & ComponentProps<"div">) {
  const box = useRef<HTMLDivElement>(null), zoom = usePreview((s) => s.zoom), x = usePreview((s) => s.x), y = usePreview((s) => s.y)
  useEffect(() => watchFingers(box.current!), [])
  useEffect(() => { fitPreview() }, [of])
  return <div {...more} ref={(e) => { box.current = e; if (typeof ref === "function") return ref(e); if (ref) ref.current = e }} data-zoomed={zoom === 1 ? undefined : zoom > 1 ? "in" : "out"} style={{ "--zoom": zoom, "--pan-x": `${x}px`, "--pan-y": `${y}px` } as CSSProperties} />
}
