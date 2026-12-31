// Dragging a file from the panel onto the timeline. A press that hardly moves stays a click.
import { useEffect, useRef, type PointerEvent as Press } from "react"
import { setEditor, type Carried } from "@/lib/editor"

/** Puts a file on the timeline: where it is let go, or at the playhead. */
export interface Placer { drop: (c: Carried, x: number, y: number, free: boolean) => void; add: (c: Carried) => void }

export function useCarry(c: Carried, placer: Placer) {
  const from = useRef<{ x: number; y: number; moved: boolean } | null>(null), swallow = useRef(false)
  const stop = () => { from.current = null; setEditor({ carried: null }) }
  useEffect(() => {
    const esc = (e: KeyboardEvent) => { if (e.key === "Escape" && from.current?.moved) { e.stopPropagation(); swallow.current = true; stop() } }
    addEventListener("keydown", esc, true)
    return () => { removeEventListener("keydown", esc, true); if (from.current) stop() }
  }, [])
  return {
    onPointerDown: (e: Press) => { if (e.button) return; swallow.current = false; from.current = { x: e.clientX, y: e.clientY, moved: false }; (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId) },
    onPointerMove: (e: Press) => {
      const f = from.current
      if (!f || (!f.moved && Math.hypot(e.clientX - f.x, e.clientY - f.y) < 4)) return
      f.moved = true
      setEditor({ carried: { ...c, x: e.clientX, y: e.clientY } })
    },
    onPointerUp: (e: Press) => { const f = from.current; if (f?.moved) { swallow.current = true; placer.drop(c, e.clientX, e.clientY, e.metaKey || e.ctrlKey) } stop() },
    onPointerCancel: stop,
    /** The click after a drag does nothing. */
    onClickCapture: (e: { stopPropagation: () => void; preventDefault: () => void }) => { if (swallow.current) { swallow.current = false; e.stopPropagation(); e.preventDefault() } },
  }
}
