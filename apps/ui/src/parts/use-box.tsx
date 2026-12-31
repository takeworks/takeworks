import { useLayoutEffect, useRef, type KeyboardEvent, type SyntheticEvent } from "react"
import { animate, appear, N } from "@/lib/motion"

/** Dialog: appears when opened, fades out before being removed when closed. Esc and clicking outside cancel, Cmd+Enter sends. */
export function useBox(enough: () => void) {
  const d = useRef<HTMLDialogElement>(null), current = useRef(false)
  useLayoutEffect(() => { d.current!.showModal(); appear(d.current) }, [])
  const exit = (after: () => void = enough) => {
    if (current.current) return
    current.current = true
    const a = animate(d.current, [{ opacity: 1, transform: "none" }, { opacity: 0, transform: "translateY(6px)" }], { duration: N.fast, fill: "both" })
    const r = () => { d.current?.close(); after() }
    if (a) a.onfinish = r; else r()
  }
  return {
    d, exit,
    ruler: {
      onCancel: (e: SyntheticEvent) => { e.preventDefault(); exit() },
      onKeyDown: (e: KeyboardEvent<HTMLDialogElement>) => { e.stopPropagation(); if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) e.currentTarget.querySelector("form")?.requestSubmit() },
    },
  }
}
