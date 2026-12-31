// The colours of a template: press one to change it, add or remove. Each keeps the colour it came from, so the server can swap it in the finished page too.
import { useEffect, useRef, useState } from "react"
import { createPortal } from "react-dom"
import { FLOAT_FADE, FLOAT_SPRING, FLOAT_SURFACE, openedBy, useFloating } from "@/components/ui/knowns/use-floating"
import { $t } from "@/lib/i18n"
import { ColourPicker } from "./colour-picker"
import { Icon } from "./icon"

/** [colour it came from ("" when added), colour now] */
export type Colours = [string, string][]
const MOST = 8
export const fromPalette = (p?: string[]): Colours => (p ?? []).map((c) => [c, c])
/** The app writes the line of colours itself, so the text box leaves it out. */
export const withoutColours = (look = "") => look.replace(/\s*(?:Main colours|Bảng màu chính): #[0-9a-f]{6}(?:, #[0-9a-f]{6})*\.(?: Use these [^\n]*)?/gi, "").trim()

export function ColourRow({ v, set, disabled }: { v: Colours; set: (v: Colours) => void; disabled?: boolean }) {
  const [on, setOn] = useState(-1), [open, setOpen] = useState(false), [via, setVia] = useState<"pointer" | "key">("pointer"), c = v[on]
  const row = useRef<HTMLDivElement>(null)
  const f = useFloating<HTMLElement, HTMLDivElement>({ open, side: "bottom", align: "start", offset: 10, anchor: () => row.current?.children[on] as HTMLElement })
  const show = (i: number, e: React.MouseEvent) => { setVia(openedBy(e.nativeEvent)); setOn(i); setOpen(!(open && i === on)) }
  const change = (hex: string) => set(v.map((x, i) => (i === on ? [x[0], hex.toUpperCase()] : x)))
  const { floatingRef, ready } = f
  const close = () => { setOpen(false); (row.current?.children[on] as HTMLElement | undefined)?.focus({ preventScroll: true }) }
  // Moves the keyboard into the panel once it is placed.
  useEffect(() => { if (ready) floatingRef.current?.focus({ preventScroll: true }) }, [ready, on, floatingRef])
  // A press outside closes only the panel, and so does Escape: the dialog around it stays.
  useEffect(() => {
    if (!open) return
    const down = (e: PointerEvent) => { const x = e.target as Element; if (!floatingRef.current?.contains(x) && !row.current?.contains(x) ) setOpen(false) }
    // Listens first, because the dialog keeps keys to itself. The code field handles its own Escape.
    const key = (e: KeyboardEvent) => { if (e.key === "Escape" && !(e.target instanceof HTMLInputElement)) { e.preventDefault(); e.stopPropagation(); close() } }
    const stay = (e: Event) => { e.preventDefault(); e.stopPropagation() }
    addEventListener("pointerdown", down, true); addEventListener("keydown", key, true); addEventListener("cancel", stay, true)
    return () => { removeEventListener("pointerdown", down, true); removeEventListener("keydown", key, true); removeEventListener("cancel", stay, true) }
  })
  return <div className="colours">
    <div role="group" aria-label={$t`Palette`} ref={row}>
      {v.map(([, now], i) => <button type="button" key={i} disabled={disabled} aria-haspopup="dialog" aria-expanded={open && i === on} aria-label={$t`Change color ${now}`} style={{ background: now }} onClick={(e) => show(i, e)} />)}
      {v.length < MOST && <button type="button" className="add" disabled={disabled} aria-label={$t`Add a color`} onClick={(e) => { set([...v, ["", "#808080"]]); setVia(openedBy(e.nativeEvent)); setOn(v.length); setOpen(true) }}><Icon n="plus" /></button>}
      {!!v.length && <small>{$t`Click a color to change it`}</small>}
    </div>
    {f.portalHost && c && createPortal(
      <div ref={floatingRef} role="dialog" aria-label={$t`Pick a color`} tabIndex={-1} data-side={f.placement} data-state={f.closing ? "closed" : "open"} data-kn-via={via} inert={f.closing || undefined} style={f.style} className={`colourPop z-50 ${FLOAT_SURFACE} ${FLOAT_FADE} ${FLOAT_SPRING}`}>
        <ColourPicker key={on} value={c[1].toUpperCase()} onChange={change} />
        <div>
          {c[0] && c[0] !== c[1] && <button type="button" className="gh sm" onClick={() => change(c[0])}>{$t`Original|color`}</button>}
          <button type="button" className="gh sm" onClick={() => { setOpen(false); set(v.filter((_, i) => i !== on)) }}>{$t`Remove|color`}</button>
          <button type="button" className="sub sm" onClick={close}>{$t`Done`}</button>
        </div>
      </div>, f.portalHost)}
  </div>
}
