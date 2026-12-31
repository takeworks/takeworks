// What is heard in the scenes an agent drew: the sentences, which can be changed here, and the effects under them
import { useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from "react"
import { serverText } from "@/lib/format"
import type { Effect, Spoken } from "@/lib/page"
import { lineAt, reflect, saveLine } from "@/lib/script-lines"
import { notify, read } from "@/lib/store"
import { stamp } from "@/lib/timeline"
import type { Video } from "@/lib/types"
import { $t } from "@/lib/i18n"

interface Row { p: Video; top: number; height: number; label: number; zoom: number; scroll: number; wide: number; /** items change places right now */ isHidden: boolean; /** nothing of it is heard */ isSilent: boolean; go: (picture: number) => void }
const inView = <T extends { start: number; end: number }>(L: T[], { label, zoom, scroll, wide }: Row) => L.filter((x) => label + x.end * zoom > scroll && label + x.start * zoom < scroll + wide + 128)
const place = (x: { start: number; end: number }, r: Row): CSSProperties => ({ left: r.label + x.start * r.zoom, width: Math.max(3, (x.end - x.start) * r.zoom - 1) })

export function SaidRow({ said, shift, canEdit, head, ...r }: Row & { head: ReactNode; said: Spoken[]; shift: (x: Spoken) => number; canEdit: boolean }) {
  const { p } = r, AX = reflect((p.sentences ?? []).map((x) => x.text), p.script ?? []), [open, setOpen] = useState<{ at: Spoken; origin: string; first?: string } | null>(null)
  const start = (x: Spoken) => {
    if (!canEdit) return notify($t`Keep or discard the edit first`)
    const n = AX[x.i] ?? -1
    if (n < 0) return notify($t`This line was just changed or removed. Wait for the new take, then edit`)
    r.go(x.start); setOpen({ at: x, origin: p.script[n]! })
  }
  const save = async (text: string) => {
    if (!open) return
    const s = text.replace(/\s+/g, " ").trim(), n = AX[open.at.i] ?? -1, j = lineAt(p, n, open.origin), id = p.id
    if (s === open.origin) return setOpen(null)
    if (j < 0) { if (p.script[n] !== undefined) setOpen({ ...open, origin: p.script[n]! }); return notify($t`The agent just changed this line. Press Enter again to use yours anyway`) }
    setOpen(null)
    if (!(await saveLine(p, j, s)) && read().p?.id === id) setOpen({ ...open, first: s })
  }
  return <div className="heRow" data-track="words" data-silent={r.isSilent ? "" : undefined} style={{ top: r.top, height: r.height }} role="group" aria-label={$t`Voice`}>
    {head}
    {!r.isHidden && inView(said, r).map((x) => {
      const n = AX[x.i] ?? -1, text = n >= 0 ? p.script[n]! : x.text, waits = text !== x.text, about = x.broken ? $t`Part of this sentence is cut off: ${text}` : waits ? text + $t` (waiting for a new take)` : text, by = shift(x)
      return <button type="button" className="heSaid" key={`${x.i} ${x.start}`} data-broken={x.broken ? "" : undefined} data-waits={waits ? "" : undefined} data-tip={about} aria-label={$t`Line ${x.i + 1}: ${about}. Double-click or press Enter to edit`} style={{ ...place(x, r), transform: by ? `translateX(${by}px)` : undefined }}
        onPointerDown={(e) => e.stopPropagation()} onClick={(e) => { if (e.detail) r.go(x.start); else start(x) }} onDoubleClick={() => start(x)}>{(x.end - x.start) * r.zoom > 26 && <span>{text}</span>}</button>
    })}
    {open && <Line key={open.first ?? open.origin} text={open.first ?? open.origin} n={open.at.i + 1} left={r.label + open.at.start * r.zoom} r={r} save={(s) => void save(s)} close={() => setOpen(null)} />}
  </div>
}

/** The field opens right over the sentence. */
function Line({ text, n, left, r, save, close }: { text: string; n: number; left: number; r: Row; save: (s: string) => void; close: () => void }) {
  const [own, setOwn] = useState(text), box = useRef<HTMLInputElement>(null), wide = Math.min(r.wide - r.label - 24, Math.max(320, text.length * 7 + 40)), at = Math.max(r.scroll + r.label + 6, Math.min(left, r.scroll + r.wide - wide - 12))
  useLayoutEffect(() => { box.current!.focus({ preventScroll: true }); box.current!.select() }, [])
  return <div className="heLine" style={{ left: at, width: wide }} onPointerDown={(e) => e.stopPropagation()}>
    <input ref={box} maxLength={400} spellCheck={false} aria-label={$t`Edit line ${n}`} value={own} onChange={(e) => setOwn(e.target.value)} onBlur={() => { if (own.trim() === text) close() }}
      onKeyDown={(e) => { e.stopPropagation(); if (e.nativeEvent.isComposing || e.keyCode === 229) return; if (e.key === "Escape") close(); else if (e.key === "Enter") { e.preventDefault(); save(own) } }} />
    <small>{own.trim() ? $t`Enter to save, Esc to cancel` : $t`Enter to remove this line, Esc to cancel`}</small>
  </div>
}

export function PageSounds({ hits, ask, head, ...r }: Row & { head: ReactNode; hits: Effect[]; ask?: (x: number, y: number, h: Effect) => void }) {
  return <div className="heRow" data-track="hits" data-silent={r.isSilent ? "" : undefined} style={{ top: r.top, height: r.height }} role="group" aria-label={$t`Sounds in the scenes`}>
    {head}
    {!r.isHidden && inView(hits, r).map((h) => {
      const e = r.p.sound_effects![h.i]!, name = serverText(e.about), about = $t`${name}, ${stamp(h.start)}, ${Math.round(e.volume * 100)}% volume`
      return <button type="button" className="heHit" key={`${h.i} ${h.start}`} data-long={h.long ? "" : undefined} data-tip={ask ? about + $t`. Double-click to ask for another` : about} aria-label={about} style={{ ...place(h, r), minWidth: 5 }} onPointerDown={(x) => x.stopPropagation()} onClick={() => r.go(h.start)} onDoubleClick={(x) => ask?.(x.clientX - 60, x.clientY - 110, h)}>{(h.end - h.start) * r.zoom > 48 && name.split(",")[0]}</button>
    })}
  </div>
}
