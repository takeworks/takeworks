// Picks one colour: a field for strength and brightness, a bar for the hue, and the code to type or paste.
import { useRef, useState } from "react"
import { hexToHsv, hsvToHex, toHex, type Hsv } from "@/lib/colour"
import { $t } from "@/lib/i18n"

const within = (n: number) => Math.max(0, Math.min(1, n))

export function ColourPicker({ value, onChange }: { value: string; onChange: (hex: string) => void }) {
  const [hsv, setHsv] = useState<Hsv>(() => hexToHsv(value)), [typed, setTyped] = useState<string>()
  const field = useRef<HTMLDivElement>(null), old = useRef(typed)
  // the colour also changes from outside, for example back to the original one
  const at = hsvToHex(hsv) === value ? hsv : hexToHsv(value, hsv)
  const pick = (next: Hsv) => { setHsv(next); setTyped(undefined); onChange(hsvToHex(next)) }
  const point = (e: React.PointerEvent) => {
    const r = field.current!.getBoundingClientRect()
    pick({ ...at, s: within((e.clientX - r.left) / r.width), v: 1 - within((e.clientY - r.top) / r.height) })
  }
  const keys = (e: React.KeyboardEvent) => {
    const step = e.shiftKey ? 0.1 : 0.01, move = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, step], ArrowDown: [0, -step] }[e.key]
    if (!move) return
    e.preventDefault()
    pick({ ...at, s: within(at.s + move[0]!), v: within(at.v + move[1]!) })
  }
  const type = (text: string) => { setTyped(text); const hex = toHex(text); if (hex && text.replace("#", "").length === 6) { setHsv(hexToHsv(hex, at)); onChange(hex) } }
  const finish = () => { const hex = typed && toHex(typed); if (hex) { setHsv(hexToHsv(hex, at)); onChange(hex) } setTyped(undefined) }
  const percent = (n: number) => Math.round(n * 100)
  return <div className="picker">
    <div
      ref={field} className="shade" role="slider" tabIndex={0} aria-label={$t`Strength and brightness`} aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent(at.s)}
      aria-valuetext={$t`Strength ${percent(at.s)}%, brightness ${percent(at.v)}%`} style={{ "--hue": at.h } as React.CSSProperties} onKeyDown={keys}
      onPointerDown={(e) => { if (e.button) return; e.currentTarget.setPointerCapture(e.pointerId); point(e) }}
      onPointerMove={(e) => { if (e.currentTarget.hasPointerCapture(e.pointerId)) point(e) }}
    ><i style={{ left: `${at.s * 100}%`, top: `${(1 - at.v) * 100}%`, background: value }} /></div>
    <input type="range" className="hue" min={0} max={359} step={1} value={Math.round(at.h) % 360} aria-label={$t`Hue`} style={{ "--hue": at.h } as React.CSSProperties} onChange={(e) => pick({ ...at, h: +e.target.value })} />
    <label className="code">
      <i style={{ background: value }} />
      <input
        aria-label={$t`Color code`} spellCheck={false} autoComplete="off" maxLength={7} value={typed ?? value} aria-invalid={typed !== undefined && !toHex(typed) && typed.length > 6}
        onFocus={(e) => { old.current = value; e.target.select() }} onChange={(e) => type(e.target.value)} onBlur={finish}
        onKeyDown={(e) => { if (e.key === "Enter") finish(); else if (e.key === "Escape" && typed !== undefined) { e.stopPropagation(); setTyped(undefined); if (old.current) onChange(old.current) } }}
      />
    </label>
  </div>
}
