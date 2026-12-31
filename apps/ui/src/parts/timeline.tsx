// Timeline: time ruler, scene strip, script layer, waveform. Drag, snap to scene edges, per-segment notes, edit sentences in place.
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode, type RefObject } from "react"
import type { Cut } from "@/lib/video-kind"
import { clamp, mmss, precise, serverText } from "@/lib/format"
import { C, setDigits, animate, appear, N, leave, still } from "@/lib/motion"
import { waveform, useTime, useTimeValue, type PlayClock } from "@/lib/playback-clock"
import { closeTooltip } from "@/lib/tooltips"
import { isOf } from "@/lib/notes"
import { notify, read, useStore } from "@/lib/store"
import type { Note, SoundEffect, Video } from "@/lib/types"
import { LockButton, type SceneTools } from "./scene-list"
import { lineAt, reflect, saveLine } from "@/lib/script-lines"
import { Icon } from "./icon"
import { List } from "./common"
import { change as changeRange, timeFine, SHORT, RangeBar, RangeArea, type Head, type Range } from "./range"
import { $t } from "@/lib/i18n"

export const PlayButton = ({ dh, shortcut }: { dh: PlayClock; shortcut?: string }) => {
  const ch = useTimeValue(dh, (d) => d.current), t = ch ? $t`Stop` : $t`Play`
  return <button className="pp" data-ch={ch ? "" : undefined} aria-label={t} data-tip={t} data-shortcut={shortcut} onClick={dh.play}><span className="symbol" aria-hidden="true" /></button>
}

function ScriptLine({ i, s, change, waiting: waiting, on, style, onKeyDown }: { i: number; s: string; change: boolean; waiting: boolean; on: boolean; style: CSSProperties; onKeyDown: (e: KeyboardEvent) => void }) {
  const net = useRef<HTMLElement>(null), old = useRef<{ s: string; change: boolean } | null>(null)
  useLayoutEffect(() => {
    if (old.current && change && (old.current.s !== s || !old.current.change)) animate(net.current, [{ transform: "scaleX(0)" }, { transform: "none" }], { duration: N.go, delay: N.fast, easing: C.past })
    old.current = { s, change }
  }, [s, change])
  return <span role="button" tabIndex={-1} data-l={i} data-tip={waiting ? s + $t` (waiting for a new take)` : s} aria-label={$t`Line ${i + 1}: ${s}. Double-click or press Enter to edit`} className={`${change ? "alwaysOn" : ""}${on ? " on" : ""}`} style={style} onKeyDown={onKeyDown}><b>{s}</b><i ref={net} /></span>
}

function Waveform({ url, D, w }: { url: string; D: number; w: number }) {
  const r = useRef<HTMLCanvasElement>(null), [failed, setBroken] = useState(false)
  useEffect(() => {
    let live = true
    setBroken(false)
    waveform(url).then(({ D: A, duration }) => {
      const cv = r.current
      if (!live || !cv || !w) return
      const h = cv.clientHeight, k = Math.min(2, devicePixelRatio || 1), x = cv.getContext("2d")!
      cv.width = w * k; cv.height = h * k
      x.scale(k, k); x.fillStyle = "#625d58"
      for (let i = 0; i < w; i += 3) {
        const t0 = ((i / w) * D) / duration * A.length, t1 = (((i + 3) / w) * D) / duration * A.length
        let m = 0
        for (let j = t0 | 0; j < t1 && j < A.length; j++) if (A[j] > m) m = A[j]
        const c = Math.max(1, m * (h - 2))
        x.fillRect(i, (h - c) / 2, 2, c)
      }
    }, () => live && setBroken(true))
    return () => { live = false }
  }, [url, D, w])
  return failed ? <p>{$t`Could not read the audio waveform`}</p> : <canvas ref={r} />
}

/** Where a sound sits on the timeline: start second and length. A one-shot sound starts before the hit second. */
const soundCell = (x: SoundEffect) => { const a = x.until ? x.t : Math.max(0, x.t - x.peak_at); return [a, (x.until ?? x.t - x.peak_at + x.duration) - a] }
const drawer = (s: string) => s.split(",")[0]
interface Edit { k: number; i: number; origin: string; wording: string }
/** passage: the segment selected for a note. typing: reports outward while Vietnamese text is still being typed. */
export function Timeline({ ref, p, cutNow, dh, captions, review, hasReview, passage, setRange, ask, typing }: {
  ref: RefObject<HTMLElement | null>; p: Video; cutNow: Cut | null; dh: PlayClock; captions: SceneTools; review: ReactNode; hasReview: boolean
  passage: { a: number; b: number } | null; setRange: (d: { a: number; b: number } | null) => void; ask: (x: number, y: number, n: Note) => void; typing: (v: boolean) => void
}) {
  return <section className="center pt" aria-label="Timeline" ref={ref}>{cutNow && <Within {...{ p, cutNow, dh, captions, review, hasReview, passage, setRange, ask, typing }} />}</section>
}
type InsideRuler = Omit<Parameters<typeof Timeline>[0], "ref" | "cutNow"> & { cutNow: Cut }
function Within({ p, cutNow, dh, captions, review, hasReview, passage, setRange, ask, typing }: InsideRuler) {
  const { D, scenes: CA, sentence, installed } = cutNow, pc = (t: number) => (t / D) * 100 + "%"
  const lane = useRef<HTMLDivElement>(null), tr = useRef<HTMLDivElement>(null), hd = useRef<HTMLDivElement>(null), tick = useRef<HTMLDivElement>(null), spacer = useRef<HTMLSpanElement>(null)
  const notes = useStore((s) => s.notes), ci = captions.ci, cc = useTimeValue(dh, (d) => Math.max(0, sentence.findLastIndex((c) => d.t >= c.start - 0.05)))
  const [w, setW] = useState(0), PX = w / D || 1, lo = useRef(0)
  useLayoutEffect(() => { const e = tr.current!, f = () => setW(e.clientWidth), clear = new ResizeObserver(f); f(); clear.observe(e); return () => clear.disconnect() }, [])
  useTime(dh, () => {
    const t = dh.t, h = hd.current!, l = lane.current!, s = Math.floor(t)
    h.style.transform = `translateX(${t * PX}px)`
    setDigits(spacer.current, precise(t), 0)
    if (h.getAttribute("aria-valuenow") !== String(s)) { h.setAttribute("aria-valuenow", String(s)); h.setAttribute("aria-valuetext", $t`${mmss(t)} of ${mmss(D)}`) }
    if (dh.current && l.scrollWidth > l.clientWidth + 1 && (t * PX < l.scrollLeft || t * PX > l.scrollLeft + l.clientWidth - 60)) l.scrollLeft = t * PX - 60
  })

  // ---- Script layer: sentences from the latest version, changed sentences have a red line
  const AX = useMemo(() => reflect(sentence.map((c) => c.text), p.script), [sentence, p.script])
  const sentenceCell = (i: number) => tr.current?.querySelector<HTMLElement>(`[data-l="${i}"]`)
  const [edit, setEditing] = useState<Edit | null>(null), editList = useMemo(() => (edit ? [edit] : []), [edit]), editCell = useRef<HTMLInputElement>(null)
  const openEdit = (i: number) => {
    if (edit) { if (edit.i === i) return; if (edit.wording.trim() !== edit.origin) return editCell.current?.focus() }
    const n = AX[i]
    if (!(n >= 0)) return notify($t`This line was just changed or removed. Wait for the new take, then edit`)
    dh.a.pause(); closeTooltip(); tick.current!.classList.remove("shown")
    setEditing({ k: Date.now(), i, origin: p.script[n], wording: p.script[n] })
  }
  const closeEdit = () => { const within = document.activeElement === editCell.current, i = edit?.i; typing(false); setEditing(null); if (within && i !== undefined) sentenceCell(i)?.focus({ preventScroll: true }) }
  const saveEdit = async () => {
    if (!edit) return
    const s = edit.wording.replace(/\s+/g, " ").trim(), n = AX[edit.i], j = lineAt(p, n, edit.origin)
    if (s === edit.origin) return closeEdit()
    if (j < 0) { if (p.script[n] !== undefined) setEditing({ ...edit, origin: p.script[n] }); return notify($t`The agent just changed this line. Press Enter again to use yours anyway`) }
    closeEdit()
    if (!(await saveLine(p, j, s)) && read().p?.id === p.id) setEditing({ ...edit, k: Date.now(), wording: s })
  }

  // ---- drag the playhead: follows the hand closely, snaps lightly near scene edges, and dragging past both ends stretches the whole strip a little then bounces back
  const xBefore = (x: number) => x - (tr.current!.getBoundingClientRect().left - lo.current), load = (x: number) => clamp(xBefore(x) / PX, 0, D - 0.02)
  const hit = (t: number) => { for (const c of CA) { const v = (t - c.a) * PX, m = Math.abs(v); if (m < 9) return c.a + 0.01 + (Math.sign(v) * Math.max(0, m - 4) * 1.8) / PX } return t }
  const gap = (x: number) => { const v = xBefore(x), q = v < 0 ? v : v > D * PX ? v - D * PX : 0, n = still() ? 0 : 12 * Math.tanh(q / 70); if (n !== lo.current) { lo.current = n; tr.current!.style.transform = n ? `translateX(${n.toFixed(2)}px)` : "" } }
  const sentenceBox = (x: number, y: number) => document.elementsFromPoint(x, y).find((e) => e.matches(".l2>span")) as HTMLElement | undefined
  /** Follows the hand until release. done(v, cancelled): cancelled means the browser interrupted it. */
  const byHand = (e: PointerEvent, go: (v: globalThis.PointerEvent) => void, done: (v: globalThis.PointerEvent, cancelled: boolean) => void) => {
    const o = tr.current!, n = new AbortController(), s = { signal: n.signal }
    o.setPointerCapture(e.pointerId)
    o.addEventListener("pointermove", go, s)
    o.addEventListener("pointerup", (v) => { n.abort(); done(v, false) }, s)
    o.addEventListener("pointercancel", (v) => { n.abort(); done(v, true) }, s)
  }
  const drag = (e: PointerEvent) => {
    const T = e.target as Element
    if (e.button || T.closest(".kk,.sl")) return
    e.preventDefault()
    if (T.closest(".rul")) return pickRange(e)
    ;(sentenceBox(e.clientX, e.clientY) ?? hd.current!).focus({ preventScroll: true })
    const play = dh.current
    if (play) dh.a.pause()
    tr.current!.getAnimations().forEach((a) => a.cancel())
    dh.drag = true; hd.current!.classList.add("drag"); tick.current!.classList.remove("shown"); closeTooltip()
    dh.mentions(hit(load(e.clientX)))
    byHand(e, (v) => { gap(v.clientX); dh.mentions(hit(load(v.clientX))) }, () => {
      dh.drag = false; hd.current?.classList.remove("drag")
      if (lo.current && tr.current) { const o = lo.current; lo.current = 0; tr.current.style.transform = ""; animate(tr.current, [{ transform: `translateX(${o}px)` }, { transform: "none" }], { duration: N.now, easing: C.now }) }
      if (play && !editCell.current) dh.running()
    })
  }
  // ---- select a segment from A to B: drag on the ruler to select, drag the two handles to adjust, drag the body to move. It sticks near scene edges or sentence edges.
  const loop = useRef(false), [looping, setLoop] = useState(false), setLoop2 = (v: boolean) => { loop.current = v; setLoop(v) }
  const view = useStore((s) => s.view)
  useEffect(() => setLoop2(false), [view]) // its button is only in Studio
  const edge = useMemo(() => [0, D, ...CA.map((c) => c.a), ...sentence.flatMap((c) => [c.start, c.end])], [D, CA, sentence])
  const peak_at = (t: number) => { let o = t, m = 7 / PX; for (const x of edge) if (Math.abs(x - t) < m) { m = Math.abs(x - t); o = x } return o }
  const choices = (d: Range | null, view?: number) => { if (!d) setLoop2(false); setRange(d); if (view !== undefined) dh.mentions(view) }
  const pickRange = (e: PointerEvent) => {
    const x0 = e.clientX, g = load(x0), old = passage
    let co_ = false
    dh.a.pause(); dh.mentions(g); choices(null); closeTooltip(); tick.current!.classList.remove("shown")
    byHand(e, (v) => {
      if (installed && Math.abs(v.clientX - x0) > 4) co_ = true
      const b = load(v.clientX)
      if (!co_) return dh.mentions(b)
      const A = peak_at(g), B = peak_at(xBefore(v.clientX) >= D * PX ? D : b), a = Math.min(A, B), z = Math.max(A, B)
      choices(a + SHORT > D ? { a: D - SHORT, b: D } : { a: +a.toFixed(2), b: +Math.max(z, a + SHORT).toFixed(2) }, B)
    }, (_, cancelled) => { if (cancelled) choices(old) })
  }
  const inRange = (e: PointerEvent, head: Head) => {
    if (e.button || !passage) return
    e.preventDefault(); e.stopPropagation()
    if (head !== "ca") (e.currentTarget as HTMLElement).focus({ preventScroll: true })
    const origin = passage, mark = head === "b" ? origin.b : origin.a, x0 = e.clientX, o = tr.current!, n = new AbortController()
    let done = false
    dh.a.pause(); closeTooltip(); tick.current!.classList.remove("shown"); o.classList.add("dragRange")
    const enough = () => { done = true; n.abort(); tr.current?.classList.remove("dragRange") }
    addEventListener("keydown", (k) => { if (k.key === "Escape") { k.preventDefault(); k.stopPropagation(); enough(); choices(origin) } }, { capture: true, signal: n.signal })
    byHand(e, (v) => {
      if (done) return
      const t = mark + (v.clientX - x0) / PX, q = peak_at(t), duration = origin.b - origin.a, r = head === "ca" && q === t ? peak_at(t + duration) - duration : q
      const m = changeRange(origin, head, r, D)
      choices(m, head === "b" ? m.b : m.a)
    }, (_, cancelled) => { if (done) return; enough(); if (cancelled) choices(origin) })
  }
  const pickScene = () => { const c = CA[ci], a = c?.a ?? 0, b = c?.b ?? D; choices({ a: +a.toFixed(2), b: +Math.max(b, a + SHORT).toFixed(2) }) }
  const editRange = () => { if (!passage) return; setLoop2(false); const r = tr.current!.getBoundingClientRect(); ask(r.left + ((passage.a + passage.b) / 2) * PX - 142, r.top - 104, { ...passage, text: "" }) }
  const playRange = () => { if (!passage) return; if (dh.current && looping) { setLoop2(false); return dh.a.pause() } setLoop2(true); dh.mentions(passage.a); dh.running() }
  useEffect(() => { if (passage && passage.b > D + 0.01) choices(null) }, [D])
  useTime(dh, () => { if (loop.current && passage && dh.current && dh.t >= passage.b - 0.02) { if (dh.t < passage.b + 0.4) dh.mentions(passage.a); else setLoop2(false) } })
  const rangeKeys = useRef((_: globalThis.KeyboardEvent) => {})
  rangeKeys.current = (e) => {
    const T = e.target as Element
    if (!installed || read().view !== "studio" || e.metaKey || e.ctrlKey || e.altKey || T.closest("input,textarea,[contenteditable]")) return
    const t = +dh.t.toFixed(2)
    if (e.code === "KeyI") choices(passage && passage.b - t >= SHORT ? { a: t, b: passage.b } : { a: Math.min(t, D - SHORT), b: Math.min(D, Math.max(t + SHORT, CA[ci]?.b ?? D)) })
    else if (e.code === "KeyO") choices(passage && t - passage.a >= SHORT ? { a: passage.a, b: t } : { a: Math.max(0, Math.min(t - SHORT, CA[ci]?.a ?? 0)), b: Math.max(t, SHORT) })
    else if (e.key === "Escape" && passage && !document.querySelector(".pop")) choices(null); else return
    e.preventDefault()
  }
  useEffect(() => { const f = (e: globalThis.KeyboardEvent) => rangeKeys.current(e); addEventListener("keydown", f); return () => removeEventListener("keydown", f) }, [])
  const cheap = (e: PointerEvent) => {
    const v = tick.current!, l = lane.current!
    if (e.pointerType === "touch" || dh.drag || e.buttons) return
    if ((e.target as Element).closest(".sl,.sel")) return v.classList.remove("shown")
    const t = load(e.clientX), x = t * PX
    v.style.transform = `translateX(${x}px)`; v.lastElementChild!.textContent = timeFine(t)
    v.classList.toggle("left", x - l.scrollLeft < 28); v.classList.toggle("right", l.scrollLeft + l.clientWidth - x < 40); v.classList.add("shown")
  }
  const firstKeys = (e: KeyboardEvent) => {
    const b = { ArrowRight: 1, ArrowLeft: -1, PageUp: 5, PageDown: -5 }[e.key]
    if (b) dh.mentions(dh.t + b * (e.shiftKey ? 5 : 1)); else if (e.key === "Home") dh.mentions(0); else if (e.key === "End") dh.mentions(D)
    else if (e.key === "Enter") { if (!e.nativeEvent.isComposing) sentenceCell(cc)?.focus({ preventScroll: true }) } else return
    e.preventDefault()
  }
  // selected sentence: arrows go to the neighboring sentence, Enter to edit, Escape returns to the playhead
  const sentenceKeys = (i: number) => (e: KeyboardEvent) => {
    const b = { ArrowRight: 1, ArrowLeft: -1 }[e.key]
    if (b) { const n = sentenceCell(i + b); if (n) { n.focus({ preventScroll: true }); dh.mentions(sentence[i + b].start + 0.01) } } else if (e.key === "Enter") openEdit(i); else if (e.key === "Escape") hd.current!.focus({ preventScroll: true }); else return
    e.preventDefault()
  }
  const mark: number[] = []
  for (let t = 0; t < D - 1.5; t += D > 120 ? 10 : 5) mark.push(t)

  return <>
    <header className={`tg${hasReview ? " review" : ""}`}>
      <div className="dh"><span className="number spacer" ref={spacer} /><small>/ {precise(D)}</small></div>
      <div className="ctl">
        {installed && <button className="pv" aria-label={$t`Previous scene`} data-tip={$t`Previous scene`} onClick={() => captions.jump(Math.max(0, ci - (dh.t - CA[ci].a < 0.6 ? 1 : 0)))}><svg viewBox="0 0 12 12"><path d="M1 1h2v10H1zM11 1v10L4 6z" /></svg></button>}
        <PlayButton dh={dh} shortcut={$t`Space`} />
        {installed && <button className="nx" aria-label={$t`Next scene`} data-tip={$t`Next scene`} onClick={() => captions.jump(Math.min(CA.length - 1, ci + 1))}><svg viewBox="0 0 12 12"><path d="M9 1h2v10H9zM1 1l7 5-7 5z" /></svg></button>}
      </div>
      <p className="tc">{installed && <>{$t`Scene ${ci + 1}: `}<b>{CA[ci]?.name}</b></>}</p>
      {installed && (passage ? <RangeBar d={passage} dh={dh} loop={looping} transcribe={playRange} edit={editRange} discard={() => choices(null)} />
        : !hasReview && <div className="cdn"><button className="sub sm" data-tip={$t`Or drag across the ruler. I sets the start, O sets the end`} onClick={pickScene}>{$t`Select range`}</button></div>)}
      <div className="xs" inert={!hasReview || !!passage} data-yields={passage ? "" : undefined}>{review}</div>
    </header>
    <div className="filesBox"><div className="lane" ref={lane}>
      <div className={`tr${cutNow.animate.length ? " hasEffects" : ""}`} ref={tr} style={{ minWidth: Math.ceil(D * 14) }} onPointerDown={drag} onPointerMove={cheap} onPointerLeave={() => tick.current!.classList.remove("shown")}
        onDoubleClick={(e) => { const td = (e.target as Element).closest<HTMLElement>("[data-td]"); if (td) { const x = cutNow.animate[+td.dataset.td!]; dh.a.pause(); return ask(e.clientX - 60, e.clientY - 110, { a: x.t, b: x.until, text: $t`Sound "${drawer(serverText(x.about))}": ` }) } const o = !(e.target as Element).closest(".sl") && sentenceBox(e.clientX, e.clientY); if (o) openEdit(+o.dataset.l!) }}>
        <div className="rul" data-tip={$t`Drag to select from A to B`}>{mark.map((t) => <span key={t} style={{ left: pc(t) }}>{mmss(t)}</span>)}</div>
        <div className="lp l1">
          {installed ? CA.map((c, i) => (
            <div key={i} className={`oc ${captions.layer(i)}`} style={{ left: pc(c.a), width: pc(c.b - c.a) }}>
              <button data-c={i} tabIndex={-1} aria-current={i === ci} aria-label={$t`Scene ${i + 1}: ${c.name}`} style={{ backgroundImage: `url(/p/${p.id}/shots/${c.picture}?${cutNow.version})` }} onClick={(e) => { if (e.detail === 0) captions.jump(i) }}><b>{i + 1}</b></button>
              <LockButton i={i} captions={captions} />
            </div>
          )) : <p>{$t`Scenes appear here once the agent has drawn them`}</p>}
        </div>
        <div className="lp l2">{sentence.map((c, i) => {
          const n = AX[i], ok = n >= 0, s = ok ? p.script[n] : c.text
          return <ScriptLine key={i} i={i} s={s} change={ok && !!p.changed?.includes(n)} waiting={s !== c.text} on={i === cc} style={{ left: pc(c.start), width: pc(c.end - c.start) }} onKeyDown={sentenceKeys(i)} />
        })}</div>
        {cutNow.animate.length > 0 && <div className="lp l3" role="list" aria-label={$t`Sound effects`}>{cutNow.animate.map((x, i) => (
          <span key={i} role="listitem" data-td={i} className={x.until ? "back" : ""} data-tip={$t`${serverText(x.about)}, ${timeFine(x.t)}${x.until ? $t` to ` + timeFine(x.until) : ""}, ${Math.round(x.volume * 100)}% volume. Double-click to change`} aria-label={`${serverText(x.about)}, ${timeFine(x.t)}`}
            style={{ left: pc(soundCell(x)[0]), width: Math.max(5, soundCell(x)[1] * PX) }}>{soundCell(x)[1] * PX > 48 && drawer(serverText(x.about))}</span>))}</div>}
        <div className="lp l4"><Waveform url={cutNow.audio} D={D} w={w} /></div>
        <div className="hoverLine" aria-hidden="true" ref={tick}><b /></div>
        <div className="playhead" role="slider" tabIndex={0} aria-label={$t`Playhead`} aria-valuemin={0} aria-valuemax={Math.floor(D)} ref={hd} onKeyDown={firstKeys} />
        {passage && <RangeArea d={passage} D={D} pc={pc} lying={inRange} patch={choices} edit={editRange} />}
        <List ds={editList} lock={(s) => s.k} mentions={() => {}} go={leave}>
          {(s) => <EditCell s={s} o={editCell} lane={lane} w={w} neo={() => sentenceCell(Math.min(s.i, sentence.length - 1))} typing={typing} change={(wording) => setEditing((x) => x && { ...x, wording })} save={saveEdit} enough={closeEdit} />}
        </List>
        <div><List ds={notes.filter((n) => isOf(n, "studio"))} lock={(n) => n.k!} mentions={appear} go={leave}>{(n) => <span className="nb" data-n={n.k} style={{ left: pc(n.a) }}>{notes.indexOf(n) + 1}{n.b && <i style={{ width: (n.b - n.a) * PX }} />}</span>}</List></div>
      </div>
    </div></div>
  </>
}

/** Edit a sentence in place: the input box grows out of exactly that sentence. */
function EditCell({ ref, s, o, lane, w, neo, change, save, enough, typing }: {
  ref?: React.Ref<HTMLElement>; s: Edit; o: RefObject<HTMLInputElement | null>; lane: RefObject<HTMLDivElement | null>; w: number
  neo: () => HTMLElement | null | undefined; change: (s: string) => void; save: () => void; enough: () => void; typing: (v: boolean) => void
}) {
  const box = useRef<HTMLDivElement | null>(null)
  const setWaiting = () => {
    const x = neo(), l = lane.current, h = box.current
    if (!x || !l || !h || l.clientWidth < 74) return
    const W = l.clientWidth - 14, r = Math.min(W - 4, Math.max(300, x.scrollWidth + 40)), t = Math.max(l.scrollLeft, Math.min(x.offsetLeft, l.scrollLeft + W - r))
    h.style.left = t + "px"; h.style.width = r + "px"
    return { l: x.offsetLeft - t, r: t + r - x.offsetLeft - x.offsetWidth }
  }
  useLayoutEffect(() => {
    const m = setWaiting(), e = o.current!
    if (m) animate(box.current, [{ clipPath: `inset(0 ${Math.max(0, m.r)}px 22px ${Math.max(0, m.l)}px round 4px)` }, { clipPath: "inset(0 0 0 0 round 4px)" }], { duration: N.slow })
    e.focus({ preventScroll: true })
    if (s.wording === s.origin) e.select(); else e.setSelectionRange(s.wording.length, s.wording.length)
  }, [])
  useLayoutEffect(() => { setWaiting() }, [w])
  return (
    <div className="sl" ref={(e) => { box.current = e; if (typeof ref === "function") ref(e); else if (ref) ref.current = e }}>
      <input ref={o} maxLength={400} spellCheck={false} aria-label={$t`Edit line ${s.i + 1}`} value={s.wording} onChange={(e) => change(e.target.value)}
        onCompositionStart={() => typing(true)} onCompositionEnd={() => typing(false)} onBlur={() => { typing(false); if (s.wording.trim() === s.origin) enough() }}
        onKeyDown={(e) => {
          e.stopPropagation()
          if (e.nativeEvent.isComposing || e.keyCode === 229) return
          if (e.key === "Tab") e.preventDefault(); else if (e.key === "Escape") enough(); else if (e.key === "Enter") { e.preventDefault(); save() }
        }} />
      <small>{s.wording.trim() ? $t`Enter to save, Esc to cancel` : $t`Enter to remove this line, Esc to cancel`}</small>
    </div>
  )
}
