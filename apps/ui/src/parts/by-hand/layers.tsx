// What lies over the main row, on the picture: clips, photos, words and objects, the one on top last. A click takes the one on top,
// with Cmd the one below it. How the hand moves them is in on-picture.tsx
import { useLayoutEffect, useRef, useState, type CSSProperties, type PointerEvent as Press, type ReactNode } from "react"
import { aspectOf } from "@/lib/aspect"
import { editor, pick, useEditor } from "@/lib/editor"
import { isSoon, layersAt, roomOf, type Shape } from "@/lib/layers"
import { cornerOf, edgeOf } from "@/lib/lettering"
import { fileIn, filterOf, sizeOf, type Size } from "@/lib/look"
import { isPlain, poseAt } from "@/lib/moves"
import { useTime, useTimeValue, type PlayClock } from "@/lib/playback-clock"
import { FPS, inFile, type Placed } from "@/lib/timeline"
import type { Video } from "@/lib/types"
import { asWhole } from "./crop-frame"
import { Drawing } from "./drawing"
import { Film } from "./film"
import type { Grip } from "./on-picture"
import { usePreview } from "@/lib/preview"
import { layerPhoto, roundOf, source } from "./screen"
import { Typing, Written } from "./words"

/** Pixels a hand may shake. */
const MOVED = 4

/** What takes a click there, the one on top first. */
const under = (x: number, y: number) => [...new Set(document.elementsFromPoint(x, y).map((e) => e.closest<HTMLElement>(".heWord[data-id]:not([data-locked])")?.dataset.id).filter((id) => id !== undefined))]

export function Layers({ p, main, L, clock, canWrite, begin }: { p: Video; main: Placed[]; L: Placed[]; clock: PlayClock; canWrite: boolean; /** the hand takes one, see on-picture.tsx */ begin: (x: number, y: number, part: Placed, grip: Grip) => void }) {
  const seen = useTimeValue(clock, () => layersAt(L, Math.floor(clock.t * FPS + 0.001)).map((x) => x.id).join()), soon = useTimeValue(clock, () => { const n = Math.floor(clock.t * FPS + 0.001); return L.filter((x) => isSoon(x, n)).map((x) => x.id).join() }), peeked = useEditor((s) => (s.peek?.item.track === "layer" ? s.peek.item.id : "")), ids = [...seen.split(","), ...soon.split(","), peeked], picked = useEditor((s) => s.picked), typing = useEditor((s) => s.typing), cropping = useEditor((s) => s.cropping), k = aspectOf(p)
  const press = (e: Press, x: Placed) => {
    if (e.button || !canWrite || x.locked) return
    e.stopPropagation(); e.preventDefault()
    const now = Math.floor(clock.t * FPS + 0.001), film = main.find((y) => now < y.end && !y.locked && !y.hidden), all = under(e.clientX, e.clientY), old = editor().picked.length === 1 ? editor().picked[0]! : "", deep = e.metaKey || e.ctrlKey
    // with Cmd the next one down, and after the last the first again. Without it a click takes the top one, but a pull moves what is selected already
    const stack = film ? [...all, film.id] : all, to = deep ? stack[(Math.max(0, stack.indexOf(old)) + 1) % stack.length]! : x.id, held = deep ? to : all.includes(old) ? old : x.id
    begin(e.clientX, e.clientY, [...L, ...main].find((y) => y.id === held)!, "move")
    if (held === to) return
    const a = new AbortController(), o = { signal: a.signal }
    addEventListener("pointerup", (m) => { a.abort(); if (Math.hypot(m.clientX - e.clientX, m.clientY - e.clientY) <= MOVED) pick([to]) }, o)
    addEventListener("pointercancel", () => a.abort(), o)
  }
  return (
    <div className="heWords" style={{ "--unit": `calc(100cqw / ${k.w})` } as CSSProperties}>
      {L.filter((x) => ids.includes(x.id)).map((x) => {
        const all = { p, x, clock, canWrite, on: picked.includes(x.id) && canWrite, press }
        if (x.text) return typing === x.id && canWrite ? <Typing key={x.id} p={p} x={{ ...x, ...place(x, Math.floor(clock.t * FPS + 0.001)) }} /> : <Written key={x.id} {...all} />
        return x.shape ? <ObjectLayer key={x.id} {...all} s={x.shape} /> : <PhotoLayer key={x.id} {...all} x={cropping === x.id ? asWhole(x) : x} isCropping={cropping === x.id} isSoon={soon.split(",").includes(x.id) && peeked !== x.id} />
      })}
    </div>
  )
}
const place = (x: Placed, picture: number) => { const { x: left, y: top } = poseAt(x, picture - x.start); return { x: left, y: top } }

export interface LayerProps { p: Video; x: Placed; clock: PlayClock; canWrite: boolean; on: boolean; press: (e: Press, x: Placed) => void }

/** Something of this size at its place, as it is in the finished file. */
export function Lying({ p, x, clock, on, press, size, isCropping, isSoon, hollow, type, children }: LayerProps & { size: Size; isCropping?: boolean; /** it is loaded but not seen yet */ isSoon?: boolean; /** only what is drawn takes a click */ hollow?: boolean; type?: () => void; children: (opacity: number) => ReactNode }) {
  const k = aspectOf(p), now = useTimeValue(clock, () => (x.path ? Math.floor(clock.t * FPS + 0.001) : x.start)), at = poseAt(x, Math.max(x.start, Math.min(now, x.end - 1)) - x.start), plain = isPlain(at) && !x.path, corner = plain ? cornerOf : edgeOf, { w, h } = size
  return <div className="heWord" data-id={x.id} data-on={on ? "" : undefined} data-locked={x.locked ? "" : undefined} data-hollow={hollow ? "" : undefined} data-crop={isCropping ? "" : undefined} data-soon={isSoon ? "" : undefined} style={{ left: `${(corner(at.x, k.w, w) / k.w) * 100}%`, top: `${(corner(at.y, k.h, h) / k.h) * 100}%`, width: `${(w / k.w) * 100}%`, height: `${(h / k.h) * 100}%`, ...(!plain && { transform: `rotate(${at.rotation}deg) scale(${at.scale})` }) }}
    onPointerDown={(e) => press(e, x)} onClick={(e) => e.stopPropagation()} onDoubleClick={(e) => { e.stopPropagation(); type?.() }}>{children(at.opacity)}</div>
}

/** A clip or a photo. */
function PhotoLayer(all: LayerProps & { isCropping: boolean; isSoon: boolean }) {
  const { p, x } = all, size = sizeOf(x, aspectOf(p)), file = fileIn(x, size), percent = (n: number) => `${+(n * 100).toFixed(4)}%`
  if (x.file.copy === "failed") return null
  const look: CSSProperties = { filter: filterOf(x.tone), ...(file ? { left: percent(file.left), top: percent(file.top), width: percent(file.w), height: percent(file.h) } : { objectFit: x.fit === "fit" ? "contain" : "cover" }) }
  return <Lying {...all} size={size}>{(opacity) => <div className="hePhoto" style={{ opacity, borderRadius: roundOf(x, size), transform: x.mirror_x || x.mirror_y ? `scale(${x.mirror_x ? -1 : 1},${x.mirror_y ? -1 : 1})` : undefined }}>
    {x.file.kind === "video" ? <Running p={p} x={x} clock={all.clock} style={look} /> : <img src={layerPhoto(p.id, x.file)} alt="" draggable={false} style={look} />}
  </div>}</Lying>
}

/** The film of a clip. It runs with the sound, or stands at the picture that is looked at. */
function Running({ p, x, clock, style }: { p: Video; x: Placed; clock: PlayClock; style: CSSProperties }) {
  const box = useRef<HTMLDivElement>(null), film = useRef<Film | null>(null), url = usePreview(() => source(p.id, x.file)), [failed, setFailed] = useState(""), peek = useEditor((s) => (s.peek?.item.id === x.id ? s.peek.picture : null))
  const show = () => {
    const picture = Math.floor(clock.t * FPS + 0.001), at = Math.max(x.start, Math.min(picture, x.end - 1))
    if (peek === null && clock.current && !clock.drag && at === picture) film.current?.run((clock.t + (x.from - x.start) / FPS) * (x.speed ?? 1), x.speed)
    else film.current?.stand(inFile(x, peek ?? at - x.start + x.from))
  }
  useLayoutEffect(() => {
    const f = (film.current = new Film(() => {}))
    // an original this window cannot play shows its small picture until the copy is there
    f.box.addEventListener("error", () => setFailed(url))
    box.current!.append(f.box); f.load(url)
    return () => { f.empty(); f.box.remove(); film.current = null }
  }, [url])
  useTime(clock, show)
  useLayoutEffect(() => { Object.assign(film.current!.box.style, { left: "", top: "", width: "", height: "", objectFit: "", ...style }); film.current!.box.hidden = failed === url })
  return <div className="heRunning" ref={box}>{failed === url && <img src={`/footage/${x.file.footage}/thumb`} alt="" draggable={false} style={style} />}</div>
}

/** Its picture has even sides and a little room, as the one of the file, so that both start at the same pixel. */
const canvas = (s: Shape, unit: number): Size => { const r = roomOf(s), half = (side: number) => 2 * Math.ceil((side * unit) / 2 + 2); return { w: half(r.w), h: half(r.h) } }

function ObjectLayer({ s, ...all }: LayerProps & { s: Shape }) {
  const k = aspectOf(all.p), unit = Math.min(k.w, k.h) / 1080, size = canvas(s, unit)
  return <Lying {...all} size={size} hollow>{(opacity) => <svg viewBox={`${-size.w / 2} ${-size.h / 2} ${size.w} ${size.h}`} aria-hidden="true" style={{ opacity }}><Drawing s={s} round={all.x.round ?? 0} unit={unit} /></svg>}</Lying>
}
