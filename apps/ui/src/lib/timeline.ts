// The timeline of a video edited by hand, as the server keeps it. Times are whole pictures, 30 in a second.
// Nothing here changes anything: the server does, with the commands at the end. While the hand drags, `drafted` shows what it will do.
import type { CaptionLine } from "./captions"
import { precise } from "./format"
import { noFileFor, OVER, type Shape } from "./layers"
import { PLAIN, type Crop, type Tone } from "./look"
import type { Ease, Keys, Motion, Path, Property, Values } from "./moves"
import { $t } from "./i18n"

export const FPS = 30
/** The shortest item, in pictures. */
export const SHORTEST = 3
/** The longest a photo may stay, in pictures. */
const LONGEST_PHOTO = 600 * FPS

export type TrackName = "layer" | "captions" | "main" | "music" | "effects"
export type ClearVoice = "off" | "light" | "normal" | "strong"
export interface Media { id: string; kind: "video" | "image" | "audio" | "scene" | "text" | "shape"; clip: string; footage: string; name: string; /** 0 for a photo */ frames: number; /** a scene: its first picture on the page */ first?: number; sound: boolean; w: number; h: number; /** a photo with parts that are clear */ clear?: boolean; copy: "ready" | "running" | "failed"; progress: number; bytes: number; problem?: string; /** a screen recording: the picture of each click, and where it was */ clicks?: [at: number, x: number, y: number][] }
/** How close a screen recording comes where somebody clicked. */
export type FollowStrength = "weak" | "medium" | "strong"
/** Whether it is the music that was made for the page. That one steps back by itself. */
export const isPageMusic = (m: Media) => m.footage === "page:music"
/** The sound of the scenes an agent drew: who speaks, the effects, or all of it when only the finished mix is there. */
export type PageSound = "voice" | "effects" | "whole"
export interface Level { volume: number; silent: boolean }
export const USUAL: Level = { volume: 1, silent: false }
export interface Item { /** its points were made from the clicks in its file. `by_hand`: and changed since */ follows?: { strength: FollowStrength; by_hand?: boolean }; /** how it comes after the one before it. Missing: at once */ transition?: { way: Way; length: number; blend_sound?: boolean }; /** how many times as fast as it was recorded. Missing: 1. `from` and `length` count pictures as they are played */ speed?: number; /** a scene: how loud the parts of the page are, the same in all scenes. Missing: as they were mixed */ sounds?: Record<PageSound, Level>; id: string; track: TrackName; /** for a layer: 1 is right above the main row, a higher one lies on top */ row?: number; /** those of its whole row: not seen, not heard, not changed */ hidden?: boolean; silent?: boolean; locked?: boolean; shape?: Shape; media: string; start: number; from: number; length: number; fit: "fill" | "fit"; volume: number; muted: boolean; /** quieter while somebody speaks elsewhere */ steps_back?: boolean; /** clearer voice: reduces steady noise and evens out speech */ clear_voice?: ClearVoice; fade_in: number; fade_out: number; /** where its middle is in the frame, 0 to 1. Missing: the middle */ x?: number; y?: number; /** 1, 0 and 1 when they are missing */ scale?: number; rotation?: number; opacity?: number; /** what is done to its picture, see look.ts */ crop?: Crop; mirror_x?: boolean; mirror_y?: boolean; round?: number; /** a colour or `blur` */ behind?: string; tone?: Tone; /** values that change, see moves.ts */ keys?: Keys; /** what the hand holds right now, before the server has it */ held?: Values; text?: Text; /** what makes a text a caption. It is seen where its words are said, see captions.ts */ caption?: Pace }
/** `words`: when each one is said, from the first picture of the caption. `at_once`: how many are seen, 0 for all. `light`: the colour of the one that is said */
export interface Pace { words: number[]; at_once: number; light?: string | null }
/** Words on the picture. `size` is in pixels of a frame whose shorter side has 1080, `width` a part of the frame. */
export interface Text { words: string; font: string; size: number; color: string; background?: string | null; outline?: string | null; /** a soft one under it */ shadow?: string | null; /** more room between letters, as a part of their size. Missing: 0 */ spacing?: number; /** from line to line, 1 is usual */ leading?: number; align: "left" | "center" | "right"; width: number }
export type Way = "cut" | "fade" | "black" | "slide" | "zoom"
/** Two items that are seen together around a cut, as the server says it: where the picture of each one is, for every picture of the video. The second one lies on top. */
export interface Crossing { id: string; after: string; start: number; end: number; /** for how many pictures each one stands still because its file has no more */ held: [number, number]; ways: [Side[], Side[]] }
export interface Side { x: number; scale: number; opacity: number }
export interface Timeline { revision: number; media: Media[]; items: Item[] }
/** An item with its file and its place in the video. */
export interface Placed extends Item { file: Media; end: number; /** for a caption: the place where it is seen here. `from` and `length` stay those of the whole one */ line?: CaptionLine; /** how its values change, from the server */ path?: Path }

export type Look = Partial<Pick<Item, "fit" | "volume" | "muted" | "steps_back" | "clear_voice" | "fade_in" | "fade_out" | "x" | "y" | "scale" | "rotation" | "opacity" | "crop" | "mirror_x" | "mirror_y" | "round" | "behind"> & { tone: Partial<Tone> } & Text & Omit<Pace, "words"> & Shape>
export type Command =
  | { do: "move"; id: string; index?: number; start?: number; track?: TrackName; row?: number; new_row?: boolean }
  | { do: "order"; ids: string[]; to: "forward" | "backward" | "front" | "back" }
  | { do: "row"; track: TrackName; row?: number; hidden?: boolean; silent?: boolean; locked?: boolean }
  | { do: "page_sound"; part: PageSound; volume?: number; silent?: boolean }
  | ({ do: "add_shape"; start: number; length: number } & Look)
  | { do: "trim"; id: string; from: number; length: number; /** for what has no pictures of its own: where it begins now */ start?: number }
  | ({ do: "add_text"; start: number; length: number; style: string } & Look)
  | { do: "split"; id: string; at: number }
  | { do: "speed"; ids: string[]; speed: number }
  | { do: "transition"; ids: string[]; way?: Way; length?: number; blend_sound?: boolean }
  | { do: "split_caption"; id: string; word: number }
  | { do: "join_captions"; ids: string[] }
  | { do: "delete" | "duplicate"; ids: string[] }
  | ({ do: "set"; ids: string[] } & Look)
  | ({ do: "key"; id: string; /** a picture of the video */ at: number; ease?: Ease } & Values)
  | { do: "move_key"; id: string; at: number; to: number }
  | { do: "delete_key"; id: string; at: number; property?: Property }
  | { do: "animate"; ids: string[]; motion?: Motion }
  | { do: "follow_clicks"; ids: string[]; /** missing: not any more */ strength?: FollowStrength; /** also where a hand set points */ replace?: boolean }
  | { do: "cut_words"; ranges: { start: number; end: number }[] }
  | { do: "fix_words"; fixes: { media: string; at: number; was: string; text: string }[] }

/** The name of a file as it is shown. Sounds of the app are named like files: fast-whoosh. */
export const nameOf = (m: Media) => (m.kind === "scene" || m.kind === "text" || m.kind === "shape" ? m.name : m.footage === "page:music" ? $t`Music` : m.footage.startsWith("sound:") ? soundName(m.name) : m.name.replace(/\.[^.]+$/, ""))
export const soundName = (s: string) => s.charAt(0).toUpperCase() + s.slice(1).replaceAll("-", " ")

/** How loud a part of the page is, in all scenes. */
export const levelOf = (L: Pick<Placed, "file" | "sounds">[], part: PageSound): Level => L.find((x) => x.file.kind === "scene")?.sounds?.[part] ?? USUAL

/** Text has no file, so it gets one that only has a name. */
export const noFile = (t: Text): Media => ({ id: "", kind: "text", clip: "", footage: "", name: t.words.replace(/\s+/g, " "), frames: 0, sound: false, w: 0, h: 0, copy: "ready", progress: 0, bytes: 0 })

/** How fast it can be. */
export const SLOWEST = 0.25, FASTEST = 4
const percent = (x: Pick<Item, "speed">) => Math.round((x.speed ?? 1) * 100)
/** The picture of the file that is shown as this one of those that are played. The same rule as on the server. */
export const inFile = (x: Pick<Item, "speed">, played: number) => Math.floor((played * percent(x)) / 100)
/** How many pictures of its file can be played at its speed. 0 for a photo. */
export const framesOf = (x: Pick<Placed, "file" | "speed">) => Math.ceil((x.file.frames * 100) / percent(x))
/** Whether it was recorded, so that it can be played faster or slower. */
export const hasSpeed = (x: Placed) => x.file.frames > 0 && x.file.kind !== "scene" && x.track !== "captions"
/** 1.5×, the way it is written on an item and in the panel. */
export const speedName = (times: number) => `${+times.toFixed(2)}×`

/** Whether it lies over the main row and stands still in itself, so both of its ends are free. */
export const isStillLayer = (x: Placed) => x.track === "layer" && !x.file.frames
/** Everything with its place, the picture first and in order. Captions have none of their own. */
export function placed(t: Timeline, items = t.items): Placed[] {
  const files = new Map(t.media.map((m) => [m.id, m]))
  let at = 0
  const place = (x: Item, start: number): Placed[] => { const file = x.text ? noFile(x.text) : x.shape ? noFileFor(x.shape) : files.get(x.media); return file ? [{ ...x, file, start, end: start + x.length }] : [] }
  return [
    ...items.filter((x) => x.track === "main").flatMap((x) => { const start = at; at += x.length; return place(x, start) }),
    // the one on top last
    ...items.filter((x) => x.track === "layer").sort((a, b) => (a.row ?? 0) - (b.row ?? 0)).flatMap((x) => place(x, x.start)),
    ...items.filter((x) => x.track === "music" || x.track === "effects").flatMap((x) => place(x, x.start)),
  ]
}
const last = (L: Placed[]) => L.reduce((n, x) => Math.max(n, x.end), 0)
/** How many of its pictures move. A scene that is longer than it was drawn holds its last picture after them. */
export const moving = (x: Pick<Placed, "file" | "from" | "length">) => (x.file.kind === "scene" ? Math.max(1, Math.min(x.length, x.file.frames - x.from)) : x.length)
/** Length of the video. The picture decides. Without one, the last sound does. */
export const lengthOf = (L: Placed[]) => last(L.filter((x) => x.track === "main")) || last(L)

/** What dragging an edge by `by` pictures leaves of an item. The same rules as on the server. */
export function trimmed(x: Placed, edge: "start" | "end", by: number): { from: number; length: number; start?: number } {
  if (isStillLayer(x)) {
    const start = edge === "end" ? x.start : Math.max(0, x.end - LONGEST_PHOTO, Math.min(x.start + by, x.end - SHORTEST))
    return { from: 0, start, length: edge === "end" ? Math.max(SHORTEST, Math.min(x.length + by, LONGEST_PHOTO)) : x.end - start }
  }
  const photo = x.file.frames === 0, scene = x.file.kind === "scene"
  if (edge === "end") return { from: x.from, length: Math.max(SHORTEST, Math.min(x.length + by, photo || scene ? LONGEST_PHOTO : framesOf(x) - x.from)) }
  if (photo) return { from: 0, length: Math.max(SHORTEST, Math.min(x.length - by, LONGEST_PHOTO)) }
  // a sound cannot start before the video does
  const least = x.track === "main" ? 0 : Math.max(0, x.from - x.start)
  const from = Math.max(least, Math.min(x.from + by, x.from + x.length - SHORTEST, scene ? x.file.frames - 1 : Infinity))
  return { from, length: x.length - (from - x.from) }
}

/** What dragging an edge of a caption asks for. The words stay where they are said. */
export function pulled(x: Placed, edge: "start" | "end", by: number): Extract<Command, { do: "trim" }> {
  // where a caption is said is counted in the file, whatever its speed
  const { start, end, from, speed } = x.line!, long = end - start, until = x.from + x.length, said = (n: number) => Math.round(n * speed)
  if (edge === "end") return { do: "trim", id: x.id, from: x.from, length: from - x.from + said(Math.max(SHORTEST, long + by)) }
  const first = from + Math.max(-from, said(Math.max(-start, Math.min(by, long - SHORTEST))))
  return { do: "trim", id: x.id, from: first, length: until - first }
}

/** The items as they will be when the hand lets go. */
export function drafted(items: Item[], c: Command): Item[] {
  if (c.do === "trim") return items.map((x) => (x.id !== c.id ? x : { ...x, from: c.from, length: c.length, start: x.track === "main" ? 0 : c.start ?? x.start + (c.from - x.from) }))
  if (c.do === "transition") return items.map((x) => {
    if (!c.ids.includes(x.id)) return x
    if (c.way === "cut") return { ...x, transition: undefined }
    const blend_sound = c.blend_sound ?? x.transition?.blend_sound
    return { ...x, transition: { way: c.way ?? x.transition?.way ?? "fade", length: c.length ?? x.transition?.length ?? 16, ...(blend_sound === false ? { blend_sound: false } : {}) } }
  })
  if (c.do === "set") return items.map((x) => (c.ids.includes(x.id) ? look(x, c) : x))
  if (c.do === "row") return items.map((x) => (x.track === c.track && (c.track !== "layer" || x.row === c.row) ? { ...x, ...known({ hidden: c.hidden, silent: c.silent, locked: c.locked }) } : x))
  if (c.do === "page_sound") return items.map((x) => (x.track === "main" ? { ...x, sounds: { voice: USUAL, effects: USUAL, whole: USUAL, ...x.sounds, [c.part]: { ...USUAL, ...x.sounds?.[c.part], ...known({ volume: c.volume, silent: c.silent }) } } } : x))
  if (c.do !== "move") return items
  const x = items.find((i) => i.id === c.id)
  if (!x) return items
  if ((x.track === "layer" && c.track !== "main") || c.track === "layer") { // a new row pushes those above it up
    const at = c.new_row ? (c.row ?? 0) + 1 : c.row ?? x.row
    return items.map((i) => (i === x ? { ...x, start: c.start ?? x.start, track: "layer" as const, row: at, ...(x.track === "main" && isPlainPhoto(x) && { fit: "fit" as const, scale: OVER }) } : c.new_row && i.track === "layer" && (i.row ?? 0) >= at! ? { ...i, row: (i.row ?? 0) + 1 } : i))
  }
  if (x.track !== "main" && c.track !== "main") return items.map((i) => (i === x ? { ...x, start: c.start ?? x.start, track: c.track ?? x.track } : i))
  const main = items.filter((i) => i.track === "main" && i !== x)
  main.splice(c.index ?? main.length, 0, x.track === "main" ? x : { ...x, track: "main", start: 0, row: 0, ...(x.fit === "fit" && x.scale === OVER && { fit: "fill" as const, scale: 1 }) })
  return [...main, ...items.filter((i) => i.track !== "main" && i !== x)]
}
/** Nobody has given it a place or a size yet. */
const isPlainPhoto = (x: Item) => (x.x ?? 0.5) === 0.5 && (x.y ?? 0.5) === 0.5 && (x.scale ?? 1) === 1 && !x.rotation && !Object.keys(x.keys ?? {}).some((k) => k !== "volume")
const known = <T extends object>(o: T) => Object.fromEntries(Object.entries(o).filter(([, v]) => v !== undefined)) as Partial<T>
/** What is set for all of it does not change any more. */
const without = (keys: Keys, values: Values): Keys => Object.fromEntries(Object.entries(keys).filter(([k]) => values[k as Property] === undefined))
const look = (item: Item, { fit, volume, muted, steps_back, clear_voice, fade_in, fade_out, x, y, scale, rotation, opacity, words, font, size, color, background, outline, shadow, spacing, leading, align, width, at_once, light, crop, mirror_x, mirror_y, round, behind, tone, figure, fill, fill_to, fill_angle, edge, thick, dash, under, wide, tall }: Look): Item =>
  ({ ...item, ...known({ fit, volume, muted, steps_back, clear_voice, fade_in, fade_out, x, y, scale, rotation, opacity, crop, mirror_x, mirror_y, round, behind }), ...(tone && { tone: { ...PLAIN, ...item.tone, ...tone } }), ...(item.keys && { keys: without(item.keys, { x, y, scale, rotation, opacity, volume }) }), ...(item.text && { text: { ...item.text, ...known({ words, font, size, color, background, outline, shadow, spacing, leading, align, width }) } }), ...(item.shape && { shape: { ...item.shape, ...known({ figure, fill, fill_to, fill_angle, edge, thick, dash, under, wide, tall }) } }), ...(item.caption && { caption: { ...item.caption, ...known({ at_once, light }) } }) })

/** Where something can click into place: every edge except those of the items that move. */
export const edges = (L: Placed[], without: string[], now: number) => [...new Set([0, now, ...L.filter((x) => !without.includes(x.id)).flatMap((x) => [x.start, x.end])])]
/** The nearest edge to one of these places, within reach. `by`: how far everything has to move for it. */
export function snap(places: number[], at: number[], reach: number): { by: number; line: number } | null {
  let best: { by: number; line: number } | null = null
  for (const p of places) for (const e of at) if (Math.abs(e - p) <= reach && (!best || Math.abs(e - p) < Math.abs(best.by))) best = { by: e - p, line: e }
  return best
}

/** Sounds that overlap go below each other. The answer: the row of each, and how many rows there are. */
export function rows(L: Placed[]): { row: Map<string, number>; count: number } {
  const ends: number[] = [], row = new Map<string, number>()
  for (const x of [...L].sort((a, b) => a.start - b.start || b.length - a.length)) {
    const free = ends.findIndex((end) => end <= x.start), r = free < 0 ? ends.length : free
    ends[r] = x.end
    row.set(x.id, r)
  }
  return { row, count: Math.max(1, ends.length) }
}

/** The time of a picture: 0:07.400. */
export const stamp = (n: number) => precise(n / FPS)
