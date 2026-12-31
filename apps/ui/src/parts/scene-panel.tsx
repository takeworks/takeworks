// The scene panel appears gradually while the agent is drawing: read the version being drawn, cut at the last complete statement, and run it in an isolated frame.
// The new version loads in the background and replaces the old one only when done, so there is no flicker. When a scene has just been drawn it pops up once on its own.
import { useEffect, useImperativeHandle, useLayoutEffect, useRef, useState, type RefObject } from "react"
import { still } from "@/lib/motion"
import { aspectOf } from "@/lib/aspect"
import { read } from "@/lib/store"
import type { Video } from "@/lib/types"
import { cutPoint, fetchDraft } from "@/lib/draft"
import { NumberBox } from "./common"
import { DraftPreview } from "./draft-preview"
import { $t } from "@/lib/i18n"

interface GridSize { W: number; g: number; c: number; w: number; h: number }
type O = { name: string; draw: boolean; a: number; d: number }
type Frame = { u: string; W: number; tall: number; shown: boolean; at: number }
export interface PanelRef { installed: () => void }

export function ScenePanel({ ref, p, count }: { ref: RefObject<PanelRef | null>; p: Video; count: (s: string) => void }) {
  const kh = aspectOf(p), E = useRef<HTMLDivElement>(null), K = useRef<HTMLDivElement>(null), pointTo = useRef<HTMLDivElement>(null), os = useRef<HTMLDivElement>(null)
  const [G, setG] = useState<GridSize | null>(null), [L, setL] = useState<O[]>([]), [done, setDone] = useState(false), [F, setF] = useState<Frame[]>([]), [src, setSrc] = useState(""), [hand, setHand] = useState<number | null>(null)
  const m = useRef({ L, G, F, lock: "", timer: 0, live: true, ask: async () => {}, i0: -2 })
  Object.assign(m.current, { L, G, F })
  const measureGrid = (): GridSize => {
    const W = K.current?.clientWidth ?? 0, g = 10, c = Math.max(kh.w > kh.h ? 2 : 3, Math.min(9, Math.floor((W + g) / ((W > 700 ? 128 : 104) * Math.max(1, (kh.w / kh.h) * 1.2))))), w = Math.floor((W - g * (c - 1)) / c)
    return { W, g, c, w, h: Math.round((w * kh.h) / kh.w) + 36 }
  }
  m.current.ask = async () => {
    const o = m.current
    clearTimeout(o.timer)
    if (!o.live) return
    if (K.current?.clientWidth) try {
      const r = await fetchDraft(p.id)
      const g = measureGrid(), is_cut = r.measure ? cutPoint(r.text) : -1, k = (r.measure ? "d" + is_cut : r.v) + "|" + g.W, current = o.F.find((x) => !x.shown)
      if (!o.live) return
      if (r.v && k !== o.lock && (!current || Date.now() - current.at > 9000)) {
        o.lock = k; setG(g); setDone(!r.measure)
        const installed = o.L.length && !still() ? o.L.map((x, i) => (x.draw ? i : "")).filter((x) => x !== "").join(".") + "." : ""
        const u = `/p/${p.id}/web/board.html?w=${g.w}&c=${g.c}&g=${g.g}&h=${g.h}&kw=${kh.w}&kh=${kh.h}&d=${r.measure ? 1 : 0}&cut=${is_cut}&co=${installed}&v=${encodeURIComponent(r.v)}`
        setSrc(`/p/${p.id}/web/board.html?look=1&cut=${is_cut}&v=${encodeURIComponent(r.measure ? String(is_cut) : r.v)}`)
        setF((F) => [...F.filter((x) => x.shown && x.u !== u), { u, W: g.W, tall: Math.ceil((o.L.length || 18) / g.c) * g.h, shown: false, at: Date.now() }])
      } else if (!r.v && !o.L.length) setG(g)
    } catch { /* if one tick is missed, the next tick asks again */ }
    clearTimeout(o.timer)
    if (o.live) o.timer = window.setTimeout(() => m.current.ask(), read().p?.running ? 2500 : 6000)
  }
  // width changed: lay out the cells again right away, hide the old picture (in the wrong place) and ask for a new one
  const installed = () => {
    const g = measureGrid(), o = m.current
    if (!g.W || g.W === o.G?.W) return
    o.i0 = -2
    if (o.L.length) { os.current!.style.transition = "none"; setG(g); setF((F) => F.filter((x) => x.W === g.W)) }
    clearTimeout(o.timer)
    o.timer = window.setTimeout(() => m.current.ask(), 60)
  }
  useImperativeHandle(ref, () => ({ installed }))
  useEffect(() => {
    const o = m.current
    o.live = true
    const transcribe = (e: MessageEvent) => {
      if (!e.data?.scenes) return
      const x = [...(K.current?.querySelectorAll("iframe") ?? [])].find((f) => f.contentWindow === e.source), u = x?.getAttribute("src")
      if (!u) return
      setF((F) => F.map((k) => (k.u === u ? { ...k, shown: true } : k)))
      setTimeout(() => setF((F) => { const i = F.findIndex((k) => k.u === u); return i > 0 ? F.slice(i) : F }), 120)
      setL((e.data.scenes as O[]).slice(0, 60).map((x) => ({ name: String(x.name).slice(0, 60), draw: !!x.draw, a: +x.a || 0, d: +x.d || 3 })))
    }
    addEventListener("message", transcribe)
    const clear = new ResizeObserver(() => setTimeout(() => o.live && installed()))
    clear.observe(K.current!)
    return () => { o.live = false; clearTimeout(o.timer); clear.disconnect(); removeEventListener("message", transcribe) }
  }, [])

  const i0 = done ? -1 : L.findIndex((x) => !x.draw), n = L.length, H = G ? Math.ceil(n / G.c) * G.h : 0, direction = G ? (G.w * kh.h) / kh.w : 0
  const working = i0 >= 0 && p.steps.visuals?.st === "running" // the pointer shows only when the agent is really drawing, and stands at that exact scene
  useLayoutEffect(() => {
    count(n ? $t`${i0 < 0 ? n : i0} / ${n} scenes` : "")
    const t = pointTo.current!, o = m.current
    if (G && working) {
      const x = (i0 % G.c) * (G.w + G.g) + G.w * 0.42, y = Math.floor(i0 / G.c) * G.h
      if (!t.classList.contains("shown")) t.style.transition = "none"
      t.style.transform = `translate(${x}px,${y + direction * 0.5}px)`
      void t.offsetWidth
      t.style.transition = ""
      const b = E.current!.parentElement!, yb = y + K.current!.offsetTop - b.offsetTop
      if (i0 !== o.i0 && !b.matches(":hover") && (yb < b.scrollTop || yb + G.h > b.scrollTop + b.clientHeight)) b.scrollTop = yb + G.h - b.clientHeight + 14
    }
    t.classList.toggle("shown", working)
    o.i0 = i0
  }, [G, L, done, working])
  const wording = !n ? $t`Working out what each line should show` : done ? $t`${n} scene(s)` : i0 < 0 ? $t`All ${n} scenes drawn, tuning the motion` : $t`Drawing scene `
  const fresh = L.findLastIndex((x) => x.draw), ix = hand != null && L[hand]?.draw ? hand : fresh, dx = L[ix]
  return (
    <div className="board" ref={E}>
      {dx && <DraftPreview passage={{ i: ix, name: dx.name, a: dx.a, d: dx.d }} src={src} kh={kh} wording={<><b>{ix + 1}</b><span>{dx.name}</span>{ix !== fresh && <button type="button" className="sub sm" onClick={() => setHand(null)}>{$t`Watch the newest`}</button>}</>} />}
      <div className="timer"><span>{wording}</span>{n > 0 && i0 >= 0 && <><NumberBox t={String(i0 + 1)} /><span>{$t` of ${n}`}</span></>}</div>
      <div className="kt" ref={K} style={{ height: H || undefined }}>
        <div className="os" ref={os}>{G && L.map((x, i) => (
          <button type="button" key={i} disabled={!x.draw} aria-pressed={i === ix} aria-label={$t`Watch scene ${i + 1}`} onClick={() => setHand(i === fresh ? null : i)} className={`o${x.draw ? " installed" : ""}${i === i0 ? " current" : ""}`} style={{ left: (i % G.c) * (G.w + G.g), top: Math.floor(i / G.c) * G.h, width: G.w }}><i style={{ height: direction }} /><small><b>{i + 1}</b><span>{x.name}</span></small></button>
        ))}</div>
        <div className="cursor" aria-hidden="true" ref={pointTo}><svg viewBox="0 0 17 17"><path d="M2 1.5 14.5 7.2 9 9.2 6.5 14.8z" strokeLinejoin="round" /></svg><span>Agent</span></div>
        {F.map((k) => <iframe key={k.u} sandbox="allow-scripts" title={$t`Scenes being drawn`} tabIndex={-1} className={k.shown ? "shown" : ""} style={{ height: H || k.tall }} src={k.u} />)}
      </div>
    </div>
  )
}
