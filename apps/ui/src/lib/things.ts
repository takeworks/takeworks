// What is in a scene an agent drew, as rows for the timeline. The page itself says what is there and when each thing is seen, see assets/preview/editor.js
import { useEffect, useState, useSyncExternalStore } from "react"
import { itemName, samePlace } from "./edits"
import { moving, type Media, type Placed } from "./timeline"
import type { ManualEdit, PictureItem, Scene, Video } from "./types"
import { sceneOf } from "./page"
import { $t } from "./i18n"

/** `from`, `to`: pictures of the page, the last one not included. `best`: the one where it is seen well. `area`: its part of the frame. `order`: what lies over what, from the outside in. `inside`: the things around it */
export interface Thing extends PictureItem { key: string; from: number; to: number; best: number; area: number; parts: number; /** it lies under something else all the time */ covered?: 1; /** all of its text, `label` is cut short */ words?: string; order: number[]; inside: string[] }
export interface ThingRow { key: string; name: string; about: string; icon: "text" | "captions" | "picture" | "object" | "shortcut"; /** one thing, or every caption */ things: Thing[] }

// ---- which scene is open. One at a time, remembered for each video
type Mark = Pick<Scene, "name" | "a">
const marks = (): [string, Mark][] => { try { const j: unknown = JSON.parse(localStorage.skOpenScenes ?? "[]"); return Array.isArray(j) ? (j as [string, Mark][]) : [] } catch { return [] } }
/** After the agent changed the video a scene can start elsewhere: then the nearest one with its name. */
const found = (scenes: Scene[], m: Mark) => scenes.filter((s) => s.name === m.name).sort((x, y) => Math.abs(x.a - m.a) - Math.abs(y.a - m.a))[0]
export function useOpenScene(p: Video): [Media | undefined, (m?: Media) => void] {
  const [mark, setMark] = useState(() => marks().find(([id]) => id === p.id)?.[1]), scene = mark && found(p.scenes ?? [], mark)
  const open = (m?: Media) => { const s = sceneOf(p, m), next = s && { name: s.name, a: s.a }; setMark(next); localStorage.skOpenScenes = JSON.stringify([...(next ? [[p.id, next]] : []), ...marks().filter(([id]) => id !== p.id)].slice(0, 60)) }
  return [scene && p.timeline?.media.find((m) => sceneOf(p, m) === scene), open]
}

// ---- asking the page. The answer is kept until the page changes
export type Seen = Thing[] | "failed"
const kept = new Map<string, Seen>(), listeners = new Set<() => void>()
const keep = (key: string, seen: Seen | null) => { if (seen) kept.set(key, seen); else kept.delete(key); for (const k of [...kept.keys()].slice(0, -40)) kept.delete(k); listeners.forEach((f) => f()) }
export const keyOf = (p: Video, m: Media) => `${p.id} ${p.version} ${m.first ?? 0} ${m.frames}`
export const useSeen = (key: string) => useSyncExternalStore((f) => (listeners.add(f), () => void listeners.delete(f)), () => kept.get(key))
export const lookAgain = (key: string) => keep(key, null)

// ---- a small picture of each, because "Drawing 3" says little. It follows the edits, the list does not
/** `svg`: the page with only this in it, `crop` is its place in there. `src`: a file of the video. */
export type ThingPicture = { src: string } | { svg: string; crop: [number, number, number, number]; frame: [number, number] }
interface Pictures { look: string; L: Record<string, ThingPicture> }
const taken = new Map<string, Pictures>()
export const usePictures = (key: string) => useSyncExternalStore((f) => (listeners.add(f), () => void listeners.delete(f)), () => taken.get(key))
const shownEdits = (edits: ManualEdit[]) => edits.map(({ hidden: _, o: _o, keys: _k, ...o }) => o)
/** Other pictures are needed when this changes. */
export const lookOf = (edits: ManualEdit[]) => JSON.stringify(shownEdits(edits))
const hasPicture = (x: Thing) => x.k === "visuals" || x.k === "picture"

/** Asks a copy of the page what is there, unless that is known, and for the pictures. What is hidden by hand is shown there, so that it has a row and can come back. */
export function useAsk(key: string, frame: { current: HTMLIFrameElement | null }, m: Media, edits: ManualEdit[]) {
  useEffect(() => {
    const look = lookOf(edits), put = (L: Pictures["L"]) => { taken.delete(key); taken.set(key, { look, L }); for (const k of [...taken.keys()].slice(0, -6)) taken.delete(k); listeners.forEach((f) => f()) }
    const picture = (L: Thing[]) => post({ pictures: { k: key, L: L.filter(hasPicture).map(({ key, g, p, d, best }) => ({ key, g, p, d, best })) } })
    const a = new AbortController(), late = setTimeout(() => { if (kept.has(key)) put({}); else keep(key, "failed") }, 25_000), post = (x: unknown) => frame.current?.contentWindow?.postMessage(x, "*")
    addEventListener("message", (e) => {
      const d = e.data as { ready?: number; things?: { k: string; L?: Thing[]; failed?: string }; pictures?: { k: string; L: Pictures["L"] } } | null
      if (!frame.current || e.source !== frame.current.contentWindow || !d) return
      if (d.ready) { post({ edits: shownEdits(edits) }); const seen = kept.get(key); if (Array.isArray(seen)) picture(seen); else post({ list: { k: key, a: m.first ?? 0, b: (m.first ?? 0) + m.frames } }) }
      if (d.things?.k === key) { keep(key, d.things.L ?? "failed"); if (d.things.L) picture(d.things.L) }
      if (d.pictures?.k === key) put(d.pictures.L)
    }, { signal: a.signal })
    return () => { a.abort(); clearTimeout(late) }
  }, [key])
}

// ---- the rows
const MOST = 8
const ICONS = { text: "text", captions: "captions", picture: "picture", visuals: "object", "3d": "shortcut" } as const
const above = (a: number[], b: number[]) => { for (let i = 0; i < Math.max(a.length, b.length); i++) if (a[i] !== b[i]) return (b[i] ?? -1) - (a[i] ?? -1); return 0 }
/** Those a person would name, the one on top first. `rest`: many alike, a haze over the scene, frames around something that has its own row, and the smallest. */
export function rowsOf(L: Thing[], edits: ManualEdit[]): { rows: ThingRow[]; rest: ThingRow[] } {
  const captions = L.filter((x) => x.k === "captions"), others = L.filter((x) => x.k !== "captions").sort((x, y) => above(x.order, y.order)), length = Math.max(1, ...L.map((x) => x.to)) - Math.min(...L.map((x) => x.from))
  const alike = (x: Thing) => (x.k === "visuals" && !x.fills ? others.filter((y) => y.k === "visuals" && y.g === x.g && y.l === x.l && y.area < x.area * 3 && x.area < y.area * 3).length : 1), isFrame = (x: Thing) => x.k === "visuals" && others.some((y) => y.inside.includes(x.key) && y.area > x.area * 0.6)
  const worth = (x: Thing) => (x.k === "3d" ? 9 : x.called ? 5 : x.ground || x.fills ? 2.5 : x.k === "visuals" ? 1 : 3) + Math.sqrt(x.area) + (x.to - x.from) / length / 2
  // a haze lies over everything else. Whoever clicks the first row means what is under it
  const minor = new Set(others.filter((x) => !!x.haze || !!x.covered || (!x.fills && !x.called && !x.ground && (isFrame(x) || alike(x) > 3)))), best = others.filter((x) => !minor.has(x)).sort((x, y) => worth(y) - worth(x)).slice(0, MOST - (captions.length ? 1 : 0)), shown = new Set(best.length || captions.length ? best : [...others].sort((x, y) => +!!x.haze - +!!y.haze).slice(0, MOST))
  const names = new Map<string, number>(), counts = new Map<string, number>(), plain = (x: Thing) => { const t = !x.called && x.k === "text" && (edits.find((o) => samePlace(o, x))?.t ?? x.words ?? x.label).replace(/\s+/g, " ").trim(); return t || itemName({ ...x, label: "" }) }
  others.forEach((x) => counts.set(plain(x), (counts.get(plain(x)) ?? 0) + 1))
  // counted in the order they come in, the way one would count them, and those behind “more” after the others
  const numbers = new Map([...others].sort((x, y) => +shown.has(y) - +shown.has(x) || x.from - y.from).map((x) => { const n = (names.get(plain(x)) ?? 0) + 1; names.set(plain(x), n); return [x.key, n] }))
  const row = (x: Thing): ThingRow => { const name = counts.get(plain(x))! > 1 ? `${plain(x)} ${numbers.get(x.key)}` : plain(x); return { key: x.key, name, about: x.k === "picture" && x.label ? `${itemName({ ...x, label: "" })}, ${x.label}` : x.k === "3d" ? $t`3D or film, drawn as one picture. Its parts cannot be picked one by one.` : name, icon: ICONS[x.k], things: [x] } }
  const said: ThingRow[] = captions.length ? [{ key: "captions", name: $t`Captions`, about: $t`Captions of this scene`, icon: "captions", things: captions }] : []
  return { rows: [...said, ...others.filter((x) => shown.has(x)).map(row)], rest: others.filter((x) => !shown.has(x)).map(row) }
}

/** Where a thing is seen in the video, one stretch for each item that shows its scene. */
export function stretches(L: Placed[], m: Media, x: Thing): { start: number; end: number; best: number; /** the picture of the page it begins with */ first: number }[] {
  return L.filter((i) => i.media === m.id).flatMap((i) => {
    const p0 = (m.first ?? 0) + i.from, p1 = p0 + moving(i), a = Math.max(x.from, p0), b = Math.min(x.to, p1)
    return b > a ? [{ start: i.start + a - p0, end: b === p1 ? i.end : i.start + b - p0, best: i.start + Math.max(a, Math.min(b - 1, x.best)) - p0, first: a }] : [] // its last picture can be held
  })
}
