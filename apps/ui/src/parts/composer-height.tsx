// The upper edge of the message box: pulled up there is more room to write. The height is kept
import { useLayoutEffect, useRef, type KeyboardEvent, type PointerEvent } from "react"
import { clamp } from "@/lib/format"
import { $t } from "@/lib/i18n"

const KEY = "skComposer", LEAST = 38, root = () => document.documentElement
/** Never more than leaves the messages room. */
const most = () => Math.max(120, Math.round(innerHeight * 0.55))
let kept: number | null = Number(localStorage.getItem(KEY)) || null
const show = (h: number | null) => { if (h === null) root().style.removeProperty("--composer"); else root().style.setProperty("--composer", `${Math.round(clamp(h, LEAST, most()))}px`) }
const keep = (h: number | null) => { kept = h === null ? null : Math.round(clamp(h, LEAST, most())); show(kept); try { if (kept === null) localStorage.removeItem(KEY); else localStorage.setItem(KEY, String(kept)) } catch { /* it cannot be kept */ } }

export function ComposerHeight() {
  const bar = useRef<HTMLDivElement>(null), drag = useRef<{ y: number; h: number; now: number } | null>(null), text = () => bar.current!.closest("form")!.querySelector("textarea")!
  const tell = () => { const e = bar.current; if (!e) return; e.setAttribute("aria-valuemin", String(LEAST)); e.setAttribute("aria-valuemax", String(most())); e.setAttribute("aria-valuenow", String(text().offsetHeight)) }
  useLayoutEffect(() => { const f = () => { show(kept); tell() }; f(); addEventListener("resize", f); return () => removeEventListener("resize", f) }, [])
  const end = (keeps: boolean) => { const d = drag.current; if (!d) return; drag.current = null; delete bar.current!.dataset.dragging; if (keeps && d.now !== d.h) keep(d.now); else show(kept); tell() }
  const down = (e: PointerEvent<HTMLElement>) => { if (e.button) return; e.preventDefault(); e.currentTarget.setPointerCapture(e.pointerId); const h = text().offsetHeight; drag.current = { y: e.clientY, h, now: h }; bar.current!.dataset.dragging = "" }
  const move = (e: PointerEvent) => { const d = drag.current; if (!d) return; d.now = d.h + d.y - e.clientY; show(d.now) }
  const key = (e: KeyboardEvent) => {
    const by = e.key === "ArrowUp" ? 1 : e.key === "ArrowDown" ? -1 : 0
    if (e.key === "Escape" && drag.current) end(false); else if (by) keep(text().offsetHeight + by * (e.shiftKey ? 63 : 21)); else if (e.key === "Home") keep(LEAST); else if (e.key === "End") keep(most()); else if (e.key === "Enter") keep(null); else return
    e.preventDefault(); e.stopPropagation(); tell()
  }
  return <div className="composerEdge_" ref={bar} role="separator" tabIndex={0} aria-orientation="horizontal" aria-label={$t`Height of the message box`} onPointerDown={down} onPointerMove={move} onPointerUp={() => end(true)} onPointerCancel={() => end(false)} onDoubleClick={() => { keep(null); tell() }} onKeyDown={key} />
}
