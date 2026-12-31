// The picture of a video on the timeline
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type MouseEvent, type PointerEvent, type ReactNode } from "react"
import { editor, pick, useEditor } from "@/lib/editor"
import { FPS } from "@/lib/timeline"
import { useEdits } from "@/lib/edits"
import { useTime, type PlayClock } from "@/lib/playback-clock"
import { aspectOf, aspectStyle } from "@/lib/aspect"
import { useCut } from "@/lib/video-kind"
import type { PageClock } from "@/lib/page"
import { useStore } from "@/lib/store"
import { onPreview, preview, startPan } from "@/lib/preview"
import type { CaptionPart } from "@/lib/captions"
import type { Crossing, Placed } from "@/lib/timeline"
import type { Note, Video } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { besideArea, circled, Loop } from "../pick-frame"
import { NoteMarks } from "../note-marks"
import { VideoFrame } from "../video-frame"
import { asWhole, CropFrame } from "./crop-frame"
import { fillAgain, OnPicture, type Grips } from "./on-picture"
import { Screen } from "./screen"
import { Layers } from "./layers"
import { Spoken } from "./spoken"

type Ask = (x: number, y: number, n: Note) => void
/** What an agent drew: its page, and how something is said about a place on it. */
export interface PageView { clock: PageClock; ask: Ask; back: (again: boolean) => void; /** its things can be changed by a click */ canEdit: boolean; /** glides between before and after */ em: boolean }

export function Player({ p, main, crossings, layers, captions, canWrite, clock, empty, page, ask, only, asking }: { p: Video; main: Placed[]; /** where one goes over into the next */ crossings?: Crossing[]; /** what lies over it, the one on top last */ layers: Placed[]; /** and what is said */ captions: CaptionPart[]; /** and whether it can be changed here */ canWrite: boolean; clock: PlayClock; empty: ReactNode; page?: PageView; /** a note on a file of the user. Left out when nobody can be asked */ ask?: Ask; /** every click leaves a note */ only: boolean; /** the note being written, so its area stays visible */ asking?: Note }) {
  const films = useRef<HTMLDivElement>(null), under = useRef<HTMLDivElement>(null), screen = useRef<Screen | null>(null), peek = useEditor((s) => s.peek), show = useRef(page?.clock); show.current = page?.clock
  useLayoutEffect(() => { const s = (screen.current = new Screen(p.id, aspectOf(p), clock, films.current!, (t) => show.current?.show(t), () => under.current)); return () => { s.close(); screen.current = null } }, [p.id, p.aspect, clock])
  const cropping = useEditor((s) => (canWrite && !only ? s.cropping : null)), whole = useMemo(() => (cropping ? main.map((x) => (x.id === cropping ? asWhole(x) : x)) : main), [main, cropping])
  useTime(clock, () => screen.current?.draw())
  useEffect(() => onPreview(() => screen.current?.draw()), []) // a light copy may be there now
  const before = useStore((s) => s.before) && !!p.review, edits = useEdits((s) => s.L), kh = useMemo(() => aspectOf(p), [p.aspect])

  useEffect(() => screen.current?.set(whole, peek?.item.track === "main" ? peek : null, cropping ? [] : crossings ?? [], page ? { url: `/p/${p.id}/web/${before ? "before" : "index"}.html?${p.version}`, edits: before ? [] : edits } : undefined))

  // the user's own films lie over the page: a click plays, a pull moves the clip. Where nothing can be moved, or with Option, drawing around something says where a note belongs
  const grips = useRef<Grips>(null), picked = useEditor((s) => s.picked), carried = useEditor((s) => s.carried), here = () => { const n = Math.floor(clock.t * FPS + 0.001); return main.find((x) => n < x.end && !x.locked && !x.hidden) }
  const scene = canWrite && !only && picked.length === 1 ? main.find((x) => x.id === picked[0] && x.file.kind === "scene") : undefined
  const frame = useRef<HTMLDivElement>(null), hand = useRef<{ x: number; y: number; path: [number, number][]; go: boolean } | null>(null), [loop, setLoop] = useState<[number, number][] | null>(null)
  const place = (e: PointerEvent): [number, number] => { const r = frame.current!.getBoundingClientRect(), f = kh.w / r.width; return [Math.round(Math.max(0, Math.min(kh.w, (e.clientX - r.left) * f))), Math.round(Math.max(0, Math.min(kh.h, (e.clientY - r.top) * f)))] }
  const down = (e: PointerEvent) => { if (e.button || !main.length || (e.target as Element).closest(".phone")) return; e.currentTarget.setPointerCapture(e.pointerId); hand.current = { x: e.clientX, y: e.clientY, path: [place(e)], go: false } }
  const move = (e: PointerEvent) => {
    const h = hand.current
    if (!h || before) return
    if (!only && !h.go && !e.altKey && preview().zoom > 1 && !picked.length) { if (Math.hypot(e.clientX - h.x, e.clientY - h.y) > 4) { hand.current = null; startPan({ clientX: h.x, clientY: h.y }) } return } // close up, a pull with nothing selected moves the view
    const x = canWrite && !only && !h.go && !e.altKey ? here() : undefined
    if (x) { if (Math.hypot(e.clientX - h.x, e.clientY - h.y) > 4) { hand.current = null; grips.current!.begin(h.x, h.y, x, "move", true) } return }
    if (!ask || (!h.go && Math.hypot(e.clientX - h.x, e.clientY - h.y) < 8)) return
    if (!h.go) { h.go = true; clock.a.pause() }
    h.path.push(place(e)); setLoop([...h.path])
  }
  const up = () => {
    const h = hand.current; hand.current = null; setLoop(null)
    if (!h) return
    if (!h.go && canWrite && !only && (editor().typing || [...layers, ...captions].some((x) => editor().picked.includes(x.id)))) return pick([])
    if (!h.go && !(only && ask)) return clock.play()
    const [x, y, w, tall] = h.go ? circled(h.path) : [...h.path[0]!, 0, 0], r = frame.current!.getBoundingClientRect()
    ask!(...besideArea(r, r.width / kh.w, x, y, w, tall), { a: +clock.t.toFixed(2), x: Math.round(x), y: Math.round(y), ...(w ? { w: Math.round(w), h: Math.round(tall) } : {}), text: "" })
  }
  const again = (e: MouseEvent) => { const x = here(); if (canWrite && x && editor().picked.includes(x.id) && !(e.target as Element).closest(".phone")) { clock.a.pause(); void fillAgain([x]) } }
  const isOver = useMemo(() => { const r = carried && frame.current?.getBoundingClientRect(); return !!r && carried.x > r.left && carried.x < r.right && carried.y > r.top && carried.y < r.bottom }, [carried])
  return (
    <div className="heView" style={aspectStyle(p)}>
      <div className="heFrame" ref={frame} data-empty={main.length ? undefined : ""} data-only={only ? "" : undefined} data-over={isOver ? "" : undefined} data-crop={cropping ? (layers.some((x) => x.id === cropping) ? "layer" : "main") : undefined} data-dark={main[0]?.hidden ? "" : undefined} onDoubleClick={again} onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={() => { hand.current = null; setLoop(null) }} aria-label={$t`Picture of the video`} role={page ? "group" : "img"}>
        {page && <div className="hePage"><div ref={under}><Page p={p} page={page} only={only} grab={scene && ((x, y) => { if (here() === scene) grips.current!.begin(x, y, scene, "move", true) })} /></div></div>}
        <div className="heFilms" ref={films} />
        {main.length > 0 && <Layers p={p} main={main} L={layers} clock={clock} canWrite={canWrite && !only} begin={(...a) => grips.current?.begin(...a)} />}
        {main.length > 0 && captions.length > 0 && !captions[0]!.hidden && <Spoken p={p} L={captions} clock={clock} canWrite={canWrite && !only && !captions[0]!.locked} />}
        {main.length > 0 && <NoteMarks clock={clock} kh={kh} asking={asking} />}
        {loop && <Loop path={loop} kh={kh} />}
        {before && <span className="nbt heWas">{$t`Previous`}</span>}
      </div>
      {canWrite && !only && main.length > 0 && <OnPicture ref={grips} p={p} L={[...main, ...layers].filter((x) => !x.hidden && !x.locked)} clock={clock} />}
      {cropping && <CropFrame key={cropping} p={p} x={[...main, ...layers].find((x) => x.id === cropping)} clock={clock} />}
      {!main.length && <div className="heEmpty">{empty}</div>}
    </div>
  )
}

/** The page stays loaded under the films, so a cut to a scene shows it at once. */
function Page({ p, page, only, grab }: { grab?: (x: number, y: number) => void; p: Video; page: PageView; only: boolean }) {
  const ref = useRef<HTMLDivElement>(null), cut = useCut(p, false), kh = useMemo(() => aspectOf(p), [p.aspect])
  return <VideoFrame ref={ref} cutNow={cut} dh={page.clock} em={page.em} hasReview={!!p.review} ask={page.ask} only={only} manual_edits={page.canEdit} kh={kh} marks={false} back={page.back} grab={grab} />
}
