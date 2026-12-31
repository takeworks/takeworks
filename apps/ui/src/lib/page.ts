// Scenes an agent drew, on the timeline: where they are on the page, and the sentences that are spoken in them
import type { PlayClock, TimeSource } from "./playback-clock"
import { FPS, moving, type Media, type Placed } from "./timeline"
import type { Note, Sentence, SoundEffect, Video } from "./types"

/** The picture that stands for a scene, and a mark that changes with its sound. */
export interface Drawn { picture?: string; sound: string }
/** Where it says how loud a part of the page is. Voice and effects have none when only the finished mix is there. */
export const partFile = (p: Video, part: "voice" | "effects", isBefore: boolean) => `/p/${p.id}/web/clips/page-${part}${isBefore ? "-before" : ""}.json?${p.sound_code ?? ""}-${p.duration}`
/** The scene of the page that an item shows. It starts at the same picture. */
export const sceneOf = (p: Video, m?: Media) => (m?.kind === "scene" && m.copy === "ready" ? p.scenes?.find((s) => Math.ceil(s.a * FPS - 0.001) === (m.first ?? 0)) : undefined)
/** What the timeline shows of each scene. `heard`: how loud the page is was measured. Until then only its pictures are shown. */
export function drawnScenes(p: Video, isBefore: boolean, heard: boolean): Map<string, Drawn> {
  const scenes = p.timeline!.media.filter((m) => m.kind === "scene" && m.copy === "ready"), sound = heard ? `/p/${p.id}/web/clips/page-sound${isBefore ? "-before" : ""}.json?${p.sound_code ?? ""}-${p.duration}` : ""
  return new Map(scenes.map((m) => { const s = sceneOf(p, m); return [m.id, { sound, picture: s && `/p/${p.id}/${isBefore ? "web/clips" : "shots"}/${s.picture}?${p.version}` }] }))
}

/** A sentence, or what is left of it, with its place in the video. */
export interface Spoken { i: number; text: string; start: number; end: number; /** part of it is cut off */ broken: boolean }
const range = (s: Sentence) => [Math.floor(s.start * FPS), Math.ceil(s.end * FPS)] as const
/** The longest bit of a sentence over the edge of a scene that stays with the sentence, in pictures. The server mixes the sound like this, in `spill.rs`. */
const SPILL = 8
/** Shorter pieces that are left of a sentence cannot be read, and hardly heard. */
const TINY = 3
/** At an edge as it was drawn: takes the bit of the sentence beyond it along (true), leaves this side of it out (false), or neither. */
function spill([first, last]: readonly [number, number], edge: number, side: "start" | "end"): boolean | null {
  if (first >= edge || last <= edge) return null
  const before = edge - first, after = last - edge, mine = side === "start" ? after : before, other = side === "start" ? before : after, isMine = side === "start" ? after > before : after <= before
  return isMine ? (other <= SPILL ? true : null) : mine <= SPILL ? false : null
}
export function spoken(L: Placed[], sentences: Sentence[]): Spoken[] {
  const out: (Spoken & { a: number; b: number; whole: number; /** said with another scene */ gone: boolean; /** where it ends when nothing goes on after it, or -1 */ late: number })[] = []
  for (const x of L) {
    if (x.file.kind !== "scene" || x.file.copy !== "ready" || x.muted) continue
    const p0 = (x.file.first ?? 0) + x.from, p1 = p0 + moving(x), end = (x.file.first ?? 0) + x.file.frames
    sentences.forEach((s, i) => {
      const [first, last] = range(s), a = Math.max(first, p0), b = Math.min(last, p1), old = out.at(-1)
      if (b <= a) return
      const start = x.start + a - p0, stop = x.start + b - p0
      const over = p1 < end || x.fade_out ? null : spill([first, last], p1, "end"), late = over ? last : over === false ? -1 : b
      if (old?.i === i && old.end === start && old.b === a) { old.end = stop; old.b = b; old.late = late; return } // a cut that is not heard
      const early = x.from || x.fade_in ? null : spill([first, last], p0, "start")
      out.push({ i, text: s.text, start, end: stop, a: early ? first : a, b, whole: last - first, broken: false, gone: early === false, late })
    })
  }
  // a picture or two of silence at an edge is no word
  const left = (s: (typeof out)[number]) => s.late - s.a
  return out.filter((s) => !s.gone && left(s) > Math.min(TINY, s.whole - 1)).map((s) => ({ i: s.i, text: s.text, start: s.start, end: s.end, broken: left(s) < s.whole - 2 }))
}
/** Where the sentences of a scene start and end, also those that are cut away now, as places in the video while an edge of it is pulled. */
export const speechEdges = (x: Placed, sentences: Sentence[]) => {
  if (x.file.kind !== "scene") return []
  const at = (picture: number) => x.start + picture - (x.file.first ?? 0) - x.from, end = (x.file.first ?? 0) + x.file.frames
  return sentences.map(range).filter(([a, b]) => b > (x.file.first ?? 0) && a < end).flatMap((r) => r.map(at))
}

/** An effect of the page, or what is left of it, with its place in the video. */
export interface Effect { i: number; start: number; end: number; /** goes on behind other sounds */ long: boolean }
export function pageEffects(L: Placed[], effects: SoundEffect[]): Effect[] {
  return L.filter((x) => x.file.kind === "scene" && x.file.copy === "ready" && !x.muted).flatMap((x) => {
    const p0 = (x.file.first ?? 0) + x.from, p1 = p0 + moving(x)
    return effects.flatMap((s, i) => {
      // a hit starts before the second it is heard at
      const from = (s.until ? s.t : Math.max(0, s.t - s.peak_at)) * FPS, to = s.until ? s.until * FPS : from + s.duration * FPS, a = Math.max(from, p0), b = Math.min(to, p1), hit = s.t * FPS
      return b > a && (s.until || (hit >= p0 && hit < p1)) ? [{ i, start: x.start + a - p0, end: x.start + b - p0, long: !!s.until }] : []
    })
  })
}

/** Where a second of the page is shown now, or null when it was cut away. */
export function onTimeline(L: Placed[], second: number): number | null {
  const at = Math.floor(second * FPS + 0.001), x = L.find((y) => y.file.kind === "scene" && y.file.copy === "ready" && at >= (y.file.first ?? 0) + y.from && at < (y.file.first ?? 0) + y.from + moving(y))
  return x ? x.start + at - (x.file.first ?? 0) - x.from : null
}

const seconds = (n: number) => +(n / FPS).toFixed(3)
/** A note about a stretch of the video, given in pictures. An agent knows the page, so each part of it is named as it is there. */
export function stretch(p: Video, L: Placed[], a: number, b: number): Note {
  const note: Note = { a: seconds(a), b: seconds(b), text: "" }
  if (!p.by_hand && !p.arranged) return note
  const inside = L.filter((x) => x.track === "main" && x.start < b && x.end > a)
  if (p.by_hand) return { ...note, item: `${inside.map((x) => x.id).join(", ")} in timeline.json` }
  const parts: (Omit<Note, "text"> & { last: number })[] = []
  for (const x of inside) {
    const scene = x.file.kind === "scene" && x.file.copy === "ready", from = Math.max(a, x.start), to = Math.min(b, x.end), by = scene ? (x.file.first ?? 0) + x.from - x.start : 0, old = parts.at(-1)
    const last = Math.max(from + by + 1, Math.min(to + by, scene ? (x.file.first ?? 0) + x.from + moving(x) : Infinity))
    if (scene && old?.last === from + by) { old.last = last; old.b = seconds(last); old.item = old.item!.replace(" in timeline.json", `, ${x.id} in timeline.json`); continue } // a cut inside a scene
    parts.push({ a: seconds(from + by), b: seconds(last), last: scene ? last : -1, item: scene ? `${x.id} in timeline.json` : `${x.id} in timeline.json, their own file ${x.file.name}, at these seconds of the cut video` })
  }
  return { ...note, parts: parts.map(({ last: _, ...x }) => x) }
}

/** The time on the page. The timeline decides which one it is, so the page and what is clicked on it follow this one. */
export class PageClock implements TimeSource {
  t = 0
  private heard = new Set<() => void>()
  constructor(private readonly clock: PlayClock) {}
  get current() { return this.clock.current }
  get a() { return this.clock.a }
  play = () => this.clock.play()
  subscribe = (f: () => void) => (this.heard.add(f), () => void this.heard.delete(f))
  show(t: number) { this.t = t; this.heard.forEach((f) => f()) }
}

// ---- one Cmd+Z for both: what is changed inside a scene, and how the scenes are cut
type Kind = "timeline" | "picture"
let done: Kind[] = [], undone: Kind[] = []
export const did = (k: Kind) => { done = [...done.slice(-200), k]; undone = [] }
export const forgetOrder = () => { done = []; undone = [] }
const next = (from: Kind[], can: Record<Kind, boolean>): Kind | null => { while (from.length) { const k = from.pop()!; if (can[k]) return k } return can.timeline ? "timeline" : can.picture ? "picture" : null }
export const lastDone = (can: Record<Kind, boolean>) => { const k = next(done, can); if (k) undone.push(k); return k }
export const lastUndone = (can: Record<Kind, boolean>) => { const k = next(undone, can); if (k) done.push(k); return k }
