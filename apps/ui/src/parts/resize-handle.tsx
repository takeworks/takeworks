// Drag handle at the panel edge: 12px hit area, a 2px line shown only when the pointer rests
import { useLayoutEffect } from "react"
import { startDrag, onDrag, readSize, dragKeys, endDrag, resetPanel, relayout, type Panel } from "@/lib/panels"

export function ResizeHandle({ k, name, board }: { k: Panel; name: string; board: string }) {
  useLayoutEffect(() => { relayout(k); readSize(k); return () => endDrag(true) }, [k])
  return (
    <div className="drag" data-handle={k} role="separator" tabIndex={0} aria-orientation="vertical" aria-label={name} aria-controls={board}
      onPointerDown={(e) => startDrag(k, e.nativeEvent, e.currentTarget)} onPointerMove={(e) => onDrag(e.nativeEvent)}
      onPointerUp={() => endDrag()} onPointerCancel={() => endDrag(true)} onLostPointerCapture={() => endDrag()}
      onDoubleClick={() => resetPanel(k)}
      onKeyDown={(e) => { if (!e.metaKey && !e.ctrlKey && !e.altKey && dragKeys(k, e.key, e.shiftKey)) { e.preventDefault(); e.stopPropagation() } }} />
  )
}
