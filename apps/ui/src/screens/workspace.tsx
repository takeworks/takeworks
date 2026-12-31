// A video that is not on the timeline: scenes that are still being drawn, or one made with a fill-in skill. The same set of panels for both modes, CSS changes the grid.
// The video frame is one element that stays put in the tree, so when the mode changes the picture flies to its new place without reloading, and the sound does not cut off.
import { hasText, aspectOf } from "@/lib/aspect"
import { useEffect, useLayoutEffect, useRef, useState } from "react"
import { createPortal } from "react-dom"
import { hasVisuals, useCut } from "@/lib/video-kind"
import { mmss, precise } from "@/lib/format"
import { C, setDigits, animate, appear, N, leave, still } from "@/lib/motion"
import { useTime } from "@/lib/playback-clock"
import { closeTooltip } from "@/lib/tooltips"
import { read, work, modeGlide, useStore, view } from "@/lib/store"
import type { Note } from "@/lib/types"
import { ScenePanel, type PanelRef } from "@/parts/scene-panel"
import { deselect, receiveEdits, readEdits, openPanel, useEdits } from "@/lib/edits"
import { useHasDraft } from "@/lib/draft"
import { foldPanel } from "@/lib/panels"
import { SegmentedControl } from "@/components/ui/knowns/segmented-control"
import { EditPanel } from "@/parts/edit-panel"
import { Icon } from "@/parts/icon"
import { SceneList, useSceneTools } from "@/parts/scene-list"
import { Gap } from "@/parts/common"
import { VideoFrame } from "@/parts/video-frame"
import { ResizeHandle } from "@/parts/resize-handle"
import { Timeline } from "@/parts/timeline"
import { PlayerBar } from "@/parts/player-bar"
import { stepPicture, ZoomBox } from "@/parts/preview-tools"
import { FPS } from "@/lib/timeline"
import { useNote } from "@/parts/use-note"
import { useReview } from "@/parts/review-bar"
import { $t } from "@/lib/i18n"
import { useMarks, type Frame } from "./marks"

/** why: what keeps the video from the timeline, when Studio is open. */
export function Workspace({ frame, why }: { frame: Frame; why: string }) {
  const { p, clock: dh, root: ws, slot } = frame
  const studio = frame.view === "studio", compact = useStore((s) => s.scenesCompact)
  const [typeIn, setTyped] = useState(false), [countScenes, setCount] = useState("")
  const [passage, setRange] = useState<{ a: number; b: number } | null>(null), { asking, ask: write, box } = useNote(frame, () => setRange(null))
  const phase = useRef<HTMLDivElement>(null), pt = useRef<HTMLElement>(null), pc = useRef<HTMLElement>(null), ps = useRef<HTMLElement>(null), tm = useRef<HTMLSpanElement>(null), board = useRef<PanelRef>(null)
  const [only, setOnly] = useState(false), [volume, setLarge] = useState(false), kh = aspectOf(p), pinCount = useStore((s) => s.notes.length), oldPin = useRef(0)
  useEffect(() => { if (oldPin.current && !pinCount || studio) setOnly(false); if (studio) setLarge(false); oldPin.current = pinCount }, [pinCount, studio]) // after sending or switching to Studio, clicking the picture plays it again
  useLayoutEffect(() => receiveEdits(p), [p])
  const openEdit = useEdits((s) => s.open), hasItem = useEdits((s) => !!s.item)
  useEffect(() => { if (hasItem && compact && studio) foldPanel("scenes") }, [hasItem, studio])
  const cutNow = useCut(p, typeIn), captions = useSceneTools(p, cutNow, dh)
  const installed = hasVisuals(p), drawing = useHasDraft(p, !installed && !!p.steps.visuals?.st), card = installed ? "installed" : drawing ? "draw" : "waiting"

  // ---- sound
  useLayoutEffect(() => { if (cutNow) dh.nap(cutNow.audio, cutNow.D); else dh.a.pause() }, [cutNow])
  frame.time.current = () => { const { item, box: h } = readEdits(); return { a: +dh.t.toFixed(2), ...(item && h ? { x: Math.round(h.x + h.w / 2), y: Math.round(h.y + h.h / 2) } : {}) } }
  useEffect(() => { const seek = (e: Event) => dh.mentions((e as CustomEvent<number>).detail); addEventListener("seek-to", seek); return () => removeEventListener("seek-to", seek) }, [])
  useTime(dh, () => { if (cutNow) setDigits(tm.current, `${precise(Math.floor(dh.t * FPS + 0.001) / FPS)} / ${mmss(cutNow.D)}`, 0) })
  const head = useRef(true), oldCard = useRef(card)
  useLayoutEffect(() => { if (!head.current && card !== oldCard.current && card !== "waiting") appear(ps.current); oldCard.current = card; head.current = false }, [card])

  // ---- pending edit version
  const { bar: reviewBar, isShown: reviewing, em, number } = useReview(p, (review, i) => captions.toScene(review.scenes[i], i))
  const toggleFold = reviewing && !studio

  // ---- shortcuts: space = play, K = lock the current scene, hold B = view the previous version
  const shortcut = useRef({ lock: () => {}, installed: false, only: (_?: boolean) => {}, volume: (_?: boolean) => {}, escape: () => {} })
  shortcut.current = { lock: () => void captions.lock(captions.ci), installed: !!cutNow, only: (v) => setOnly(v ?? !only), volume: (v) => setLarge(v ?? !volume), escape: () => { if (volume) setLarge(false); else if (only) setOnly(false); else if (!studio) { setRange(null); deselect() } } }
  useEffect(() => {
    const n = new AbortController(), o = { signal: n.signal }
    addEventListener("keydown", (e) => {
      const T = e.target as Element
      if (!shortcut.current.installed || T.closest("input,textarea,[contenteditable]") || e.metaKey || e.ctrlKey || e.altKey) return
      if (e.key === " " && !T.closest("button,a,summary")) { e.preventDefault(); if (!e.repeat) dh.play() } else if ((e.key === "ArrowRight" || e.key === "ArrowLeft") && read().view === "chat" && !e.defaultPrevented && !T.closest("[role=slider],[role=separator],[role=tab],[role=radio],[role=menu]")) { e.preventDefault(); stepPicture(dh, (e.key === "ArrowRight" ? 1 : -1) * (e.shiftKey ? FPS : 1)) } else if (e.repeat) return
      else if (e.code === "KeyK" && read().view === "studio") shortcut.current.lock(); else if (e.code === "KeyB") number(true); else if (e.code === "KeyC" && read().view === "chat") shortcut.current.only(); else if (e.code === "KeyF" && read().view === "chat") shortcut.current.volume(); else if (e.key === "Escape") shortcut.current.escape()
    }, o)
    addEventListener("keyup", (e) => { if (e.code === "KeyB" && read().before) number(false) }, o)
    addEventListener("blur", () => { if (read().before) number(false) }, o)
    return () => n.abort()
  }, [])

  // ---- entering and leaving Studio: measure what is currently visible (even mid-flight), change the grid, then continue the flight from that exact spot
  const fly = useRef<Animation[]>([])
  useEffect(() => {
    const Q = (s: string) => ws.current!.querySelector<HTMLElement>(s)
    modeGlide.measure = () => {
      closeTooltip()
      const signed_in = read().view === "chat", swap = (e: HTMLElement | null): e is HTMLElement => !!e?.getClientRects().length, opacity = (e: HTMLElement | null) => (swap(e) ? +getComputedStyle(e).opacity : 0)
      const r0 = swap(phase.current) ? phase.current.getBoundingClientRect() : null, th = Q(".th"), dtp = Q(".ps .dt"), remember = Q(".learnCard_"), bgl = Q(".bgl")
      const out = [pt.current, pc.current].filter(swap).map((e) => ({ e, r: e.getBoundingClientRect(), o: opacity(e) })), m0 = new Map([th, pc.current, dtp, remember, pt.current, bgl].map((e) => [e, opacity(e)]))
      fly.current.forEach((a) => { a.onfinish = a.oncancel = null; a.cancel() })
      fly.current = []
      for (const e of [pt.current!, pc.current!]) { e.classList.remove("leaving"); e.style.cssText = ""; e.inert = false }
      return () => {
        board.current?.installed()
        if (still()) return
        const running = (e: HTMLElement, kf: Keyframe[], o: KeyframeAnimationOptions, after?: () => void) => {
          const a = animate(e, kf, o)
          if (!a) return
          fly.current.push(a)
          a.onfinish = () => { fly.current = fly.current.filter((x) => x !== a); after?.() }
        }
        const p_ = phase.current!
        if (r0 && swap(p_)) {
          const r = p_.getBoundingClientRect()
          ws.current!.classList.add("floatingChat")
          running(p_, [{ transform: `translate(${r0.left - r.left}px,${r0.top - r.top}px) scale(${r0.width / r.width})` }, { transform: "none" }], { duration: N.glide, easing: C.glide }, () => ws.current?.classList.remove("floatingChat"))
        } else ws.current!.classList.remove("floatingChat")
        ;(signed_in ? [th, dtp, pc.current, bgl, pt.current] : [th, dtp, remember, bgl]).filter(swap).forEach((e, i) =>
          running(e, [{ opacity: Math.min(0.9, !signed_in || e === th || e === dtp || e === bgl ? 0 : m0.get(e)!), transform: `translateY(${signed_in ? 14 : 8}px)` }, { opacity: 1, transform: "none" }], { duration: N.slow, delay: i * 34 }))
        if (!signed_in) out.forEach(({ e, r, o }, i) => {
          e.classList.add("leaving"); e.inert = true
          e.style.cssText = `left:${r.left}px;top:${r.top}px;width:${r.width}px;height:${r.height}px`
          running(e, [{ opacity: o, transform: "none" }, { opacity: 0, transform: "translateY(10px)" }], { duration: N.fast, delay: i * 24, fill: "both" }, () => { e.classList.remove("leaving"); e.style.cssText = ""; e.inert = false; e.getAnimations().forEach((a) => a.cancel()) })
        })
      }
    }
    return () => { modeGlide.measure = undefined }
  }, [])

  const ask = (x: number, y: number, n: Note) => { dh.a.pause(); write(x, y, n) }
  useMarks(frame, { cards: card, expanded: volume ? "" : undefined, timeline: cutNow ? "" : undefined, collapsed: compact ? "" : undefined, edit: openEdit ? "" : undefined })
  const duration = !installed ? countScenes : studio ? `${mmss(p.duration)}, ${hasText(p)}` : `${hasText(p)}, ${mmss(p.duration)}`
  return (
    <>
      {slot && createPortal(<Gap open={toggleFold} c="dgf"><div className="dg">{reviewBar}</div></Gap>, slot)}
      <SceneList ref={pc} p={p} cutNow={cutNow} dh={dh} captions={captions} edit={studio && openEdit ? <EditPanel p={p} /> : null}
        change={<SegmentedControl size="sm" role="tablist" aria-label={$t`Right panel`} value={openEdit ? "edit" : "scenes"} onValueChange={(v) => openPanel(v === "edit")} options={[{ value: "scenes", label: $t`Scenes` }, { value: "edit", label: $t`Edit|by hand` }]} />} />
      {studio && installed && <ResizeHandle k="scenes" name={$t`Resize scenes panel`} board="scenes-panel" />}
      {!studio && installed && <ResizeHandle key={p.id} k="view" name={$t`Resize preview`} board="preview-panel" />}
      <section className="center ps" id="preview-panel" aria-label="Video" ref={ps}>
        <header className="dt">
          <b className="tn">{studio ? (drawing ? $t`Scenes panel` : $t`Stage`) : installed ? "Video" : $t`Scenes|list`}</b>
          <div className="r"><span className="strip">{duration}</span><button className="gh sm undo" hidden={!installed || !p.undo || !!p.review} disabled={p.running} data-tip={$t`Back to previous version`} aria-label={$t`Back to previous version`} onClick={() => work("undo")}><Icon n="undo" />{$t`Previous`}</button>{installed && !studio && <button type="button" className="sub sm" data-tip={$t`Switch view`} data-shortcut="Tab" onClick={() => view("studio")}><Icon n="shortcut" />{$t`Open Studio`}</button>}</div>
        </header>
        <ZoomBox className="cvb" of={`${p.id} ${frame.view} ${volume}`}>
          <VideoFrame ref={phase} cutNow={cutNow} dh={dh} em={em} hasReview={!!p.review} ask={ask} only={only} manual_edits={studio} kh={kh} asking={asking} />
          <div className="bgl" hidden={!drawing}>{drawing && <ScenePanel ref={board} p={p} count={setCount} />}</div>
          <div className="emp" hidden={installed || drawing}>
            {p.waiting ? <><b>{$t`The agent is waiting for you`}</b>{$t`Once you answer, it works through to a finished video.`}</> : p.running ? <><b>{$t`Nothing drawn yet`}</b>{$t`Scenes show up here as the agent draws them.`}</> : <b>{$t`No picture yet`}</b>}
          </div>
        </ZoomBox>
        {why && installed && <p className="whyNot" role="note">{why}</p>}
        <PlayerBar D={p.duration || 1} scenes={(p.scenes ?? []).map((c) => ({ a: c.a, picture: c.picture && `/p/${p.id}/shots/${c.picture}?${p.version}` }))} dh={dh} tm={tm} only={only} setOnly={setOnly} passage={passage} setRange={setRange} ask={ask} volume={volume} setLarge={setLarge} hidden={!installed} />
      </section>
      <Timeline ref={pt} p={p} cutNow={cutNow} dh={dh} captions={captions} hasReview={reviewing} review={reviewBar} passage={passage} setRange={setRange} ask={ask} typing={setTyped} />
      {box}
    </>
  )
}
