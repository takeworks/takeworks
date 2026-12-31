// How the preview is watched: how loud, how light, and how close. None of it changes the video or its export
import { useSyncExternalStore } from "react"
import { clamp } from "./format"
import { call, read } from "./store"

export interface Preview { /** 0 to 1 */ volume: number; muted: boolean; /** fewer pictures of a drawn scene and smaller films, for a computer that stutters */ light: boolean; /** 1: it fits */ zoom: number; /** window pixels away from the middle */ x: number; y: number }
export const CLOSEST = 4, FARTHEST = 0.25
const KEY = "skPreview"
let s: Preview = { volume: 1, muted: false, light: false, zoom: 1, x: 0, y: 0 }
try {
  const j = JSON.parse(localStorage.getItem(KEY) ?? "{}")
  s = { ...s, volume: Number.isFinite(j.volume) ? clamp(j.volume, 0, 1) : 1, muted: j.muted === true, light: j.light === true }
} catch { /* a broken one starts anew */ }
const listeners = new Set<() => void>()
export const preview = () => s
export const onPreview = (f: () => void) => (listeners.add(f), () => void listeners.delete(f))
export const usePreview = <T extends number | boolean | string>(choose: (s: Preview) => T) => useSyncExternalStore(onPreview, () => choose(s))
function set(d: Partial<Preview>) {
  s = { ...s, ...d }
  if ("volume" in d || "muted" in d || "light" in d) try { localStorage.setItem(KEY, JSON.stringify({ volume: s.volume, muted: s.muted, light: s.light })) } catch { /* it cannot be kept */ }
  listeners.forEach((f) => f())
}

/** Moving the bar off zero is heard at once. */
export const setVolume = (volume: number) => set({ volume: clamp(volume, 0, 1), muted: volume <= 0 })
export const toggleSound = () => set(s.muted && !s.volume ? { muted: false, volume: 0.5 } : { muted: !s.muted })
/** What a player gets: ears hear loudness by the power of it, so half the bar sounds like half. */
export const loudness = () => s.volume ** 2

// ---- light
/** `<video>/<clip>` of what has a light copy. */
const light = new Set<string>()
export const hasLight = (video: string, clip: string) => s.light && light.has(`${video}/${clip}`)
let asked = 0
/** Asks for the light copies of a video until all are there. */
export async function wantLight(video: string) {
  const mine = ++asked
  for (let last = -1, still = 0; s.light && mine === asked && read().id === video && still < 90; still++) {
    const d = await call<{ ready: string[]; left: number }>(`${video}/light`, {}).catch(() => null)
    if (!d) return
    d.ready.forEach((c) => light.add(`${video}/${c}`))
    if (d.ready.length !== last) { last = d.ready.length; still = 0; set({}) }
    if (!d.left) return
    await new Promise((r) => setTimeout(r, 2000))
  }
}
export const toggleLight = () => set({ light: !s.light })

// ---- how close
/** What the picture is seen in, and its size when it fits. */
const sizes = () => {
  const view = document.querySelector<HTMLElement>("#preview-panel .heView,#preview-panel .cvb"), frame = view?.querySelector<HTMLElement>(".heFrame,.phone")
  return view && frame ? { view: view.getBoundingClientRect(), w: frame.offsetWidth, h: frame.offsetHeight, r: frame.getBoundingClientRect() } : null
}
const place = (zoom: number, x: number, y: number, z = sizes()): Partial<Preview> => {
  if (!z || zoom <= 1) return { zoom, x: 0, y: 0 }
  const reach = (side: number, room: number) => Math.max(0, (side * zoom - room) / 2) + 40
  const mx = reach(z.w, z.view.width), my = reach(z.h, z.view.height)
  return { zoom, x: Math.round(clamp(x, -mx, mx)), y: Math.round(clamp(y, -my, my)) }
}
/** A place in the window stays where it is, else the middle does. */
export function zoomTo(to: number, at?: { x: number; y: number }) {
  const zoom = Math.abs(to - 1) < 0.03 ? 1 : clamp(to, FARTHEST, CLOSEST), z = sizes()
  if (!z) return
  const cx = z.r.left + z.r.width / 2, cy = z.r.top + z.r.height / 2, k = zoom / s.zoom, ax = at?.x ?? z.view.left + z.view.width / 2, ay = at?.y ?? z.view.top + z.view.height / 2
  set(place(zoom, s.x + (ax - cx) * (1 - k), s.y + (ay - cy) * (1 - k), z))
}
export const fitPreview = () => { if (s.zoom !== 1 || s.x || s.y) set({ zoom: 1, x: 0, y: 0 }) }
export const panBy = (dx: number, dy: number) => { if (s.zoom > 1) set(place(s.zoom, s.x + dx, s.y + dy)) }
/** The hand takes the picture along. Only where there is more of it than can be seen. */
export function startPan(e: { clientX: number; clientY: number }) {
  if (s.zoom <= 1) return false
  const a = new AbortController(), o = { signal: a.signal }, from = { X: e.clientX, Y: e.clientY, x: s.x, y: s.y }, done = () => { a.abort(); delete document.documentElement.dataset.panning }
  document.documentElement.dataset.panning = ""
  addEventListener("pointermove", (m) => set(place(s.zoom, from.x + m.clientX - from.X, from.y + m.clientY - from.Y)), o)
  addEventListener("pointerup", done, o); addEventListener("pointercancel", done, o); addEventListener("blur", done, o)
  return true
}
/** Two fingers, or the wheel with Cmd or Ctrl, come closer. Without them they move what is close already. */
export function watchFingers(e: HTMLElement) {
  const a = new AbortController(), o = { signal: a.signal }
  let scale = 0
  e.addEventListener("wheel", (w) => {
    if (w.defaultPrevented) return // the selected item took it
    if (w.ctrlKey || w.metaKey) { w.preventDefault(); if (!scale) zoomTo(s.zoom * Math.exp(-w.deltaY / (w.deltaMode ? 6 : 160)), { x: w.clientX, y: w.clientY }) }
    else if (s.zoom > 1) { w.preventDefault(); panBy(-(w.shiftKey && !w.deltaX ? w.deltaY : w.deltaX), w.shiftKey && !w.deltaX ? 0 : -w.deltaY) }
  }, { ...o, passive: false })
  // the Mac window tells how far apart the fingers are
  const g = (f: (e: Event & { scale: number; clientX: number; clientY: number }) => void) => (ev: Event) => { if (ev.defaultPrevented) return; ev.preventDefault(); f(ev as never) }
  e.addEventListener("gesturestart", g(() => { scale = s.zoom }), o)
  e.addEventListener("gesturechange", g((ev) => { if (scale) zoomTo(scale * ev.scale, { x: ev.clientX, y: ev.clientY }) }), o)
  e.addEventListener("gestureend", g(() => { scale = 0 }), o)
  e.addEventListener("pointerdown", (p) => { // the wheel button, or beside the picture
    if (p.button === 1 || (p.button === 0 && !(p.target as Element).closest(".heFrame,.phone,.heGrips,button,.heCorner"))) { if (startPan(p)) p.preventDefault() }
  }, { ...o, capture: true })
  return () => a.abort()
}
