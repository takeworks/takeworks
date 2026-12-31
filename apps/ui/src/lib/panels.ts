// Resize the two side panels: the sidebar and the Scene panel in Studio. Behavior follows the skill knu-split-panes (Knowns UI),
// but the width is written to the grid's CSS variable, because Studio is a grid with a horizontal timeline below, not a single row.
// While dragging, only the variable is written, once per frame. React redraws only when a panel collapses or expands.
import { still } from "./motion"
import { patch, read } from "./store"
import { $t } from "@/lib/i18n"

export type Panel = "sidebar" | "scenes" | "view" | "tools"
export const COMPACT = 52
const clamp = (v: number, a: number, b: number) => Math.min(b, Math.max(a, v))
/** Past the limit, dragging gets heavier and never reaches max. */
const rubber = (d: number, max: number) => (d > 0 ? (max * d) / (d + max) : 0)
const em = (t: number) => 1 - (1 - t) ** 3

const widthOf = (q: string) => document.querySelector<HTMLElement>(q)?.offsetWidth ?? 0
const neverFolds = (k: Panel) => k === "view" || k === "tools"
/** cap: the widest the middle part can be while still having room. direction: dragging right makes it wider (1) or narrower (-1). */
const B = {
  sidebar: { name: $t`Sidebar`, min: 200, max: 360, direction: 1, md: () => 236, cap: () => innerWidth - 520 },
  scenes: { name: $t`Scenes panel`, min: 200, max: 360, direction: -1, md: () => Math.round(clamp(innerWidth * 0.17, 208, 248)), cap: () => { const w = document.body.classList.contains("studio") ? widthOf(".ws") : 0; return w ? w - widthOf(".ws>.th") - widthOf(".phone") - 48 : Infinity } },
  // Preview panel in Chat: resizable only, no collapse. Landscape video gets the wider size
  view: { name: $t`Preview`, min: 330, max: 2400, direction: -1, md: () => Math.round((widthOf(".ws") || innerWidth - 244) * (document.querySelector(".ws[data-wide]") ? 0.58 : 0.46)), cap: () => (widthOf(".ws") || innerWidth - 244) - 368 },
  // Next to the picture on the timeline. Its controls need their room
  tools: { name: $t`Right panel`, min: 280, max: 480, direction: -1, md: () => Math.round(clamp(innerWidth * 0.25, 280, 340)), cap: () => innerWidth - 420 },
}
const CA: Panel[] = ["sidebar", "scenes", "view", "tools"], THRESHOLD = (k: Panel) => (neverFolds(k) ? -1e9 : (B[k].min + COMPACT) / 2)
const maxOf = (k: Panel) => Math.max(B[k].min, Math.min(B[k].max, B[k].cap()))

// w: the size the user picked when opening, null means none picked. When the window narrows it only shows smaller, without forgetting the picked size
type Kept = { w: number | null; collapsed: boolean }
const STORAGE_KEY = "skPanels"
const remember: Record<Panel, Kept> = { sidebar: { w: null, collapsed: innerWidth < 1280 }, scenes: { w: null, collapsed: false }, view: { w: null, collapsed: false }, tools: { w: null, collapsed: false } }
try {
  const j = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "{}")
  for (const k of CA) if (j[k] && typeof j[k].collapsed === "boolean") remember[k] = { w: Number.isFinite(j[k].w) ? j[k].w : null, collapsed: j[k].collapsed }
} catch { /* if the saved copy is corrupt, use the default */ }
const save = () => { try { localStorage.setItem(STORAGE_KEY, JSON.stringify(remember)) } catch { /* the browser does not allow saving */ } }

const storeKey = { sidebar: "narrow", scenes: "scenesCompact", view: null, tools: null } as const
const shownWidth: Record<Panel, number> = { sidebar: 0, scenes: 0, view: 0, tools: 0 }
const openSize = (k: Panel) => clamp(remember[k].w ?? B[k].md(), B[k].min, maxOf(k))

function draw(k: Panel, w: number, collapsed: boolean, clear = (w - COMPACT) / (B[k].min - COMPACT)) {
  shownWidth[k] = w
  const s = document.documentElement.style
  s.setProperty(`--${k}`, w.toFixed(1) + "px")
  s.setProperty(`--${k}-shown`, clamp(collapsed ? 0 : clear, 0, 1).toFixed(3))
  const kk = storeKey[k]
  if (kk && read()[kk] !== collapsed) patch({ [kk]: collapsed })
  readSize(k)
}
/** Screen readers read the panel size here. */
export function readSize(k: Panel) {
  const e = document.querySelector(`[data-handle=${k}]`), w = Math.round(shownWidth[k])
  if (!e) return
  e.setAttribute("aria-valuemin", String(neverFolds(k) ? B[k].min : COMPACT)); e.setAttribute("aria-valuemax", String(Math.round(maxOf(k)))); e.setAttribute("aria-valuenow", String(w))
  e.setAttribute("aria-valuetext", remember[k].collapsed ? $t`${B[k].name} collapsed` : $t`${B[k].name} ${w} pixels wide`)
}

const anim: Record<Panel, number> = { sidebar: 0, scenes: 0, view: 0, tools: 0 }
function running(k: Panel, ms: number) {
  cancelAnimationFrame(anim[k])
  const { collapsed } = remember[k], started = shownWidth[k], until = collapsed ? COMPACT : openSize(k), t0 = performance.now()
  document.documentElement.style.setProperty(`--${k}-w`, openSize(k) + "px")
  if (still() || Math.abs(until - started) < 0.5) return draw(k, until, collapsed)
  const steps = (t: number) => {
    const e = clamp((t - t0) / ms, 0, 1)
    draw(k, started + (until - started) * em(e), collapsed)
    if (e < 1) anim[k] = requestAnimationFrame(steps)
  }
  anim[k] = requestAnimationFrame(steps)
}
function settle(k: Panel, d: Partial<Kept>, ms: number) { Object.assign(remember[k], d); save(); running(k, ms) }
export const foldPanel = (k: Panel) => settle(k, { collapsed: !remember[k].collapsed }, 220)
export const resetPanel = (k: Panel) => settle(k, { w: null, collapsed: false }, 260)

// ---- drag with mouse or hand
interface Drag { k: Panel; e: HTMLElement; x0: number; x: number; w0: number; firstRecording: boolean; cap: number; raf: number; masked: string; started: number; at: number; translate: number }
let d: Drag | null = null
function aspect(t: number) {
  if (!d) return
  d.raf = 0
  const { k, firstRecording } = d, { min, direction } = B[k], raw = d.w0 + (d.x - d.x0) * direction, md = clamp(B[k].md(), min, d.cap), ng = THRESHOLD(k)
  const [translate, masked] = raw <= ng ? [firstRecording ? COMPACT + rubber(raw - COMPACT, 10) : COMPACT, "collapsed"]
    : raw < min ? (firstRecording ? [min, "open"] : [min - rubber(min - raw, 16), "day"])
    : Math.abs(raw - md) <= 8 ? [md, "hit"] : [Math.min(raw, d.cap), "follow"]
  // when the mode changes (snap to a mark, collapse, expand), glide to it instead of jumping
  if (masked !== d.masked) { if (d.masked) { d.started = shownWidth[k]; d.at = t } d.masked = masked; d.e.toggleAttribute("data-hit", masked === "hit") }
  d.translate = translate
  const e = still() ? 1 : clamp((t - d.at) / 140, 0, 1)
  draw(k, d.started + (translate - d.started) * em(e), masked === "collapsed", masked === "day" ? (raw - ng) / (min - ng) : undefined)
  if (e < 1) d.raf = requestAnimationFrame(aspect)
}
export function startDrag(k: Panel, ev: PointerEvent, e: HTMLElement) {
  if (ev.button || d) return
  cancelAnimationFrame(anim[k])
  try { e.setPointerCapture(ev.pointerId) } catch { /* the pointer was just released */ }
  d = { k, e, x0: ev.clientX, x: ev.clientX, w0: shownWidth[k], firstRecording: remember[k].collapsed, cap: maxOf(k), raf: 0, masked: "", started: 0, at: -1e9, translate: 0 }
  document.documentElement.dataset.dragging = k
  e.dataset.dragging = ""
  addEventListener("keydown", escKey, true)
}
export function onDrag(ev: PointerEvent) {
  if (!d || (ev.clientX === d.x && !d.masked)) return
  d.x = ev.clientX
  d.raf ||= requestAnimationFrame(aspect)
}
export function endDrag(cancelled = false) {
  if (!d) return
  const c = d
  if (c.raf && !cancelled) { cancelAnimationFrame(c.raf); aspect(performance.now()) } // the last move has not been drawn yet
  cancelAnimationFrame(c.raf)
  d = null
  delete document.documentElement.dataset.dragging; delete c.e.dataset.dragging; c.e.removeAttribute("data-hit")
  removeEventListener("keydown", escKey, true)
  if (cancelled) return draw(c.k, c.firstRecording ? COMPACT : openSize(c.k), c.firstRecording)
  if (!c.masked) return running(c.k, 120) // click only, no drag
  if (c.masked === "collapsed") return settle(c.k, { collapsed: true }, 180)
  settle(c.k, { collapsed: false, w: c.masked === "hit" ? null : c.masked === "follow" ? Math.round(c.translate) : B[c.k].min }, 220)
}
const escKey = (e: KeyboardEvent) => { if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); endDrag(true) } }

/** Keyboard while focus is on the drag handle. Returns true if the key was used. */
export function dragKeys(k: Panel, key: string, shift: boolean) {
  const heading = key === "ArrowRight" ? 1 : key === "ArrowLeft" ? -1 : 0, { min, direction } = B[k], cap = maxOf(k)
  if (heading) {
    const b = heading * direction * (shift ? 40 : 8)
    if (remember[k].collapsed) { if (b > 0) settle(k, { collapsed: false, w: min }, 120) } else settle(k, { w: clamp(openSize(k) + b, min, cap) }, 120)
  } else if (key === "Home" || key === "End") settle(k, { collapsed: false, w: key === "Home" ? min : cap }, 120)
  else if (key === "Enter") { if (neverFolds(k)) resetPanel(k); else foldPanel(k) }
  else return false
  return true
}

/** Called before the first paint, so reloading the page does not jump in size. */
export function startPanels() {
  const stack = () => { if (!d) for (const k of CA) { cancelAnimationFrame(anim[k]); document.documentElement.style.setProperty(`--${k}-w`, openSize(k) + "px"); draw(k, remember[k].collapsed ? COMPACT : openSize(k), remember[k].collapsed) } }
  stack()
  addEventListener("resize", stack)
}
/** Only on entering Studio do we know how much room the middle part has. */
export const relayout = (k: Panel) => { if (!d) { cancelAnimationFrame(anim[k]); draw(k, remember[k].collapsed ? COMPACT : openSize(k), remember[k].collapsed) } }
