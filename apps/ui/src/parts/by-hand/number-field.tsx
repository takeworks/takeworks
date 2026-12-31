// A small number: typed, or pulled sideways like a slider without its line
import { useRef, useState, type KeyboardEvent, type PointerEvent as Press } from "react"
import { clamp } from "@/lib/format"

/** Pixels a hand may shake before it pulls. */
const MOVED = 3

export function NumberField({ name, sign, unit = "", v, min, max, read = (n) => n, live, change, cancel }: { /** what a typed number means */ read?: (n: number) => number; name: string; /** a letter in front of it */ sign?: string; unit?: string; v: number; min: number; max: number; /** while the hand pulls it */ live: (v: number) => void; change: (v: number) => void; cancel: () => void }) {
  const [own, show] = useState<string | null>(null), typed = useRef<string | null>(null), field = useRef<HTMLInputElement>(null), setOwn = (s: string | null) => { typed.current = s; show(s) }
  const fit = (n: number) => clamp(Math.round(n), min, max)
  const end = (keep: boolean) => {
    const s = keep && typed.current !== null ? /-?\d+([.,]\d+)?/.exec(typed.current)?.[0].replace(",", ".") : undefined
    setOwn(null)
    if (s !== undefined && fit(read(+s)) !== Math.round(v)) change(fit(read(+s)))
  }
  const press = (e: Press) => {
    if (e.button || document.activeElement === field.current) return
    e.preventDefault()
    ;(document.activeElement as HTMLElement | null)?.blur()
    const a = new AbortController(), o = { signal: a.signal }, x0 = e.clientX
    let to = v, moved = false
    addEventListener("pointermove", (m) => {
      const by = m.clientX - x0
      if (!moved && Math.abs(by) <= MOVED) return
      moved = true
      live((to = fit(v + by * (m.shiftKey ? 10 : 1))))
    }, o)
    const done = (keep: boolean) => { a.abort(); if (!moved) { if (keep) field.current?.focus() } else if (keep && to !== v) change(to); else cancel() }
    addEventListener("pointerup", () => done(true), o)
    addEventListener("pointercancel", () => done(false), o)
    addEventListener("keydown", (k) => { if (k.key === "Escape") { k.preventDefault(); k.stopPropagation(); done(false) } }, { ...o, capture: true })
  }
  const key = (e: KeyboardEvent) => {
    const way = e.key === "ArrowUp" ? 1 : e.key === "ArrowDown" ? -1 : 0
    if (way) { e.preventDefault(); e.stopPropagation(); setOwn(null); return change(fit(v + way * (e.shiftKey ? 10 : 1))) }
    if (e.key !== "Enter" && e.key !== "Escape") return
    e.preventDefault(); e.stopPropagation()
    end(e.key === "Enter")
    field.current!.blur()
  }
  return <label className="heNumber" onPointerDown={press} onMouseDown={(e) => { if (document.activeElement !== field.current) e.preventDefault() }} onClick={(e) => e.preventDefault()}>{sign && <i aria-hidden="true">{sign}</i>}
    <input ref={field} inputMode="decimal" spellCheck={false} aria-label={name} value={own ?? `${Math.round(v)}${unit}`} onChange={(e) => setOwn(e.target.value)} onFocus={(e) => e.currentTarget.select()} onBlur={() => end(true)} onKeyDown={key} />
  </label>
}
