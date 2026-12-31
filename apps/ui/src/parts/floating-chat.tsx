// Floating chat in Studio: normally just an input box under the picture, click to expand into a conversation panel, it can be dragged, or pinned back to the left column
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type PointerEvent, type RefObject } from "react"
import { C, animate, N } from "@/lib/motion"
import type { Video } from "@/lib/types"
import { useSyncExternalStore } from "react"
import { $t } from "@/lib/i18n"
import { Icon } from "./icon"
import { ElapsedTime } from "./common"
import { Shimmer, ThinkingGlyph } from "./thinking-glyph"
import { CellButton } from "./cell-button"
import { currentJob } from "@/lib/current-job"

const listeners = new Set<() => void>()
let kind = localStorage.skChat !== "column"
const setKind = (floating: boolean) => { kind = floating; localStorage.skChat = floating ? "floating" : "column"; listeners.forEach((f) => f()) }
/** true: floating chat. false: pinned in the left column. */
export const useChatStyle = () => useSyncExternalStore((f) => (listeners.add(f), () => void listeners.delete(f)), () => kind)

let isHidden = localStorage.skChatHidden === "1"
export const hideChat = (hidden: boolean) => { isHidden = hidden; localStorage.skChatHidden = hidden ? "1" : ""; listeners.forEach((f) => f()) }
/** Put away in Studio, where everything also works without it. */
export const useChatHidden = () => useSyncExternalStore((f) => (listeners.add(f), () => void listeners.delete(f)), () => isHidden)

type Place = { x: number; y: number; w: number; h: number }
const read = (): Place | null => { try { const j = JSON.parse(localStorage.skChatPlace ?? "null"); return j && [j.x, j.y, j.w, j.h].every(Number.isFinite) ? j : null } catch { return null } }
const clamp = (v: number, a: number, b: number) => Math.max(a, Math.min(Math.max(a, b), v))

export interface FloatingChat { open: boolean; openUp: () => void; recorded: () => void; kind: CSSProperties | undefined; drag: (e: PointerEvent<HTMLElement>, installed?: boolean) => void }
/** ep: if the agent is waiting for an answer it must be open, so the question is not hidden. */
export function useFloatingChat(r: RefObject<HTMLElement | null>, story: boolean, ep: boolean): FloatingChat {
  const [open, setOpen] = useState(ep), [waiting, setWaiting] = useState<Place | null>(read), old = useRef<DOMRect | null>(null)
  const change = useCallback((v: boolean) => { old.current = r.current!.getBoundingClientRect(); setOpen(v) }, [])
  useEffect(() => { if (ep && story) change(true) }, [ep, story])
  useLayoutEffect(() => {
    const e = r.current, a = old.current
    old.current = null
    if (!e || !a || !story) return
    const b = e.getBoundingClientRect()
    animate(e, [{ opacity: 0.4, transform: `translate(${a.left - b.left}px,${a.bottom - b.bottom}px)` }, { opacity: 1, transform: "none" }], { duration: N.slow, easing: C.glide })
    const f = e.querySelector(".flow"); if (open && f) f.scrollTop = 1e6
  }, [open])
  useEffect(() => {
    if (!open || !story) return
    const f = (e: KeyboardEvent) => { if (e.key === "Escape" && r.current?.contains(document.activeElement) && !document.querySelector(".mb:not([hidden]),[role=menu]")) { e.stopPropagation(); change(false) } }
    addEventListener("keydown", f); return () => removeEventListener("keydown", f)
  }, [open, story])
  const aspect = () => r.current!.closest(".ws,.he")!.getBoundingClientRect()
  const drag = (e: PointerEvent<HTMLElement>, installed = false) => {
    if (e.button || (e.target as Element).closest("button")) return
    e.preventDefault()
    const o = e.currentTarget, k = aspect(), b = r.current!.getBoundingClientRect(), x0 = e.clientX, y0 = e.clientY, g: Place = { x: b.left - k.left, y: b.top - k.top, w: b.width, h: b.height }, n = new AbortController()
    let fresh = g
    o.setPointerCapture(e.pointerId)
    o.addEventListener("pointermove", (ev) => {
      const v = ev as unknown as MouseEvent
      const dx = v.clientX - x0, dy = v.clientY - y0
      fresh = installed ? { ...g, w: clamp(g.w + dx, 300, Math.min(640, k.width - g.x - 8)), h: clamp(g.h + dy, 260, k.height - g.y - 8) } : { ...g, x: clamp(g.x + dx, 8, k.width - g.w - 8), y: clamp(g.y + dy, 8, k.height - g.h - 8) }
      setWaiting(fresh)
    }, { signal: n.signal })
    for (const t of ["pointerup", "pointercancel"] as const) o.addEventListener(t, () => { n.abort(); localStorage.skChatPlace = JSON.stringify(fresh) }, { signal: n.signal })
  }
  // when the window gets smaller, drag the panel back inside so it does not get lost outside
  const [, draw] = useState(0)
  useEffect(() => { const f = () => draw((x) => x + 1); addEventListener("resize", f); return () => removeEventListener("resize", f) }, [])
  let kind: CSSProperties | undefined
  if (open && waiting && r.current) { const k = aspect(), w = Math.min(waiting.w, k.width - 16), h = Math.min(waiting.h, k.height - 16); kind = { left: clamp(waiting.x, 8, k.width - w - 8), top: clamp(waiting.y, 8, k.height - h - 8), width: w, height: h, right: "auto", bottom: "auto", maxHeight: "none" } }
  return { open, openUp: () => change(true), recorded: () => change(false), kind, drag }
}

/** Panel header while open: the place to grab to drag, pin, and collapse. */
export function FloatingChatHead({ cn, p }: { cn: FloatingChat; p: Video }) {
  if (!cn.open) return null
  return <>
    <header className="cnd_" onPointerDown={cn.drag}><b>{$t`Chat`}</b>{p.running && <small><i className="cnx_" />{$t`working`}</small>}<i className="spacer_" />
      <CellButton music={$t`Dock to the left`} icon={<Icon n="board" />} onClick={() => setKind(false)} />
      <CellButton music={$t`Collapse`} shortcut="Esc" icon={<Icon n="textV" />} onClick={cn.recorded} /></header>
    <i className="cng_" role="presentation" onPointerDown={(e) => cn.drag(e, true)} />
  </>
}
/** While pinned in the left column in Studio: a button to make it float again. */
export const RepinButton = ({ cn }: { cn: FloatingChat }) => <div className="cnp_"><CellButton music={$t`Float chat over the video`} icon={<Icon n="shrink" />} onClick={() => { setKind(true); cn.recorded() }} /></div>

/** One line above the input box while collapsed: how far the agent has got, or the last sentence said. Click to open the whole conversation. */
export function FloatingChatRow({ p, open }: { p: Video; open: () => void }) {
  const v = currentJob(p), c = p.error || p.messages.findLast((x) => !x.me)?.text.split("\n").map((x) => x.replace(/[*_`#]+|^\s*[-•]\s*/g, "").trim()).find(Boolean) || $t`View conversation`
  return <button type="button" className="cnt_" data-running={v ? "" : undefined} aria-label={$t`Open the conversation`} onClick={open}>{v && <ThinkingGlyph id={`${p.id} ${v.name} ${v.started}`} />}<span>{v ? <Shimmer text={v.name} /> : c}</span>{v?.started && <ElapsedTime started={v.started} card="small" />}<Icon n="textV" /></button>
}
