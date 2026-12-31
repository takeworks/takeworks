// What the hand is doing in the editor: what is selected, what is being dragged, and the line of commands to the server.
import { useSyncExternalStore } from "react"
import { captionItems, captionParts } from "./captions"
import type { Values } from "./moves"
import { did } from "./page"
import type { PlayClock } from "./playback-clock"
import { read, work, workOn } from "./store"
import { drafted, FPS, isStillLayer, placed, pulled, type Command, type Item, type Look, type PageSound, type Placed, type TrackName } from "./timeline"

export type Tab = "scenes" | "footage" | "sounds" | "words" | "captions" | "edit"
/** A file on its way from the panel to the timeline. */
export interface Carried { footage: string; name: string; kind: "video" | "image" | "audio"; track?: TrackName; /** in pictures, as far as known */ length: number }
interface Editor {
  picked: readonly string[]; tab: Tab
  /** the row of the page's sound that is selected */ part: PageSound | null
  /** what the timeline shows until the server answers */ draft: Item[] | null
  /** the picture of a file to show instead of the video, while an edge is dragged */ peek: { item: Placed; picture: number } | null
  /** the text that is being typed on the picture */ typing: string | null
  /** the clip whose picture is being cut */ cropping: string | null
  carried: (Carried & { x: number; y: number }) | null
  /** a change of one caption is one for all of them */ together: boolean
}
const fresh: Editor = { part: null, picked: [], tab: "footage", draft: null, peek: null, typing: null, cropping: null, carried: null, together: true }
let s = fresh
const heard = new Set<() => void>()
export const editor = () => s
export const setEditor = (d: Partial<Editor>) => { s = { ...s, ...d }; heard.forEach((f) => f()) }
const listen = (f: () => void) => (heard.add(f), () => void heard.delete(f))
export const useEditor = <T,>(choose: (s: Editor) => T) => useSyncExternalStore(listen, () => choose(s))
export const resetEditor = () => setEditor(fresh)
/** What was selected in each video when it was left. */
const leftPicked = new Map<string, readonly string[]>()
export const leaveEditor = (id: string) => { leftPicked.set(id, s.picked); resetEditor() }
export const returnToEditor = (id: string) => { const there = ids(), L = (leftPicked.get(id) ?? []).filter((x) => there.has(x)); if (L.length) pick(L) }

/** A new text stays at least this long, so that it can be read. */
const SHORTEST_TEXT = FPS

let before: Tab = "footage" // the tab to go back to when nothing is selected
export const showTab = (tab: Tab) => { if (tab !== "edit") before = tab; setEditor({ tab }) }
export function pick(ids: readonly string[]) {
  if (s.tab !== "edit") before = s.tab
  const isCaption = ids.length > 0 && captionItems(timeline()).filter((x) => ids.includes(x.id)).length === ids.length
  setEditor({ part: null, picked: ids, typing: null, cropping: null, tab: isCaption ? "captions" : ids.length ? "edit" : before })
}

/** Selects a row of the page's sound: its volume is in the panel. */
export function pickPart(part: PageSound) { pick([]); setEditor({ part, tab: "edit" }) }

export const timeline = () => read().p?.timeline ?? null
export const placedNow = () => { const t = timeline(); return t ? placed(t) : [] }

// Commands wait for each other, so that each one is made for what the one before left.
let line: Promise<unknown> = Promise.resolve()
const send = (make: () => object | null, id = read().id) => {
  const run = async () => { const d = make(); return d ? await workOn(id, "timeline", d) : false }
  const answer = line.then(run, run)
  line = answer
  return answer
}
const ids = () => new Set(timeline()?.items.map((x) => x.id))
/** Selects what was not there before. */
const pickNew = (old: Set<string>, from: Item[] = timeline()?.items ?? []) => { const L = from.filter((x) => !old.has(x.id)); if (L.length) pick(L.map((x) => x.id)) }

export async function edit(...commands: Command[]) {
  const t = timeline(), { id } = read()
  if (!t || !commands.length) return false
  const draft = commands.reduce(drafted, s.draft ?? t.items)
  setEditor({ draft })
  // words are cut by their place, which is another one as soon as anything before them changed
  const base = commands.some((c) => c.do === "cut_words") ? t.revision : undefined
  const ok = await send(() => ({ do: "edit", commands, base }))
  if (s.draft === draft) setEditor({ draft: null }) // a later change has its own
  if (read().id !== id) return false // nothing to select in the video that is open now
  if (ok) did("timeline")
  return ok
}
export async function use(c: Pick<Carried, "footage" | "track">, at: { index?: number; start?: number; row?: number; new_row?: boolean } = {}, id = read().id) {
  let old = ids()
  const ok = await send(() => { old = ids(); return { do: "use", footage: c.footage, track: c.track, ...at } }, id)
  if (read().id !== id) return ok
  // the panel stays where it is, so that the next file can be added right away
  const L = timeline()?.items.filter((x) => !old.has(x.id)).map((x) => x.id) ?? []
  if (ok && L.length) { setEditor({ picked: L }); did("timeline") }
  return ok
}
export const retry = (media: string) => send(() => ({ do: "retry", media }))
const back = async (d: "undo" | "redo") => { await send(() => ({ do: d })); keepPicked() }
export const undo = () => back("undo")
export const redo = () => back("redo")
/** Never keeps something selected that is gone, and never selects something else instead. */
function keepPicked() { const there = ids(), left = s.picked.filter((id) => there.has(id)); if (left.length !== s.picked.length) pick(left) }

const captionsNow = () => { const p = read().p; return p ? captionParts(p.captions, p.timeline?.items) : [] }
const chosen = () => { const L = [...placedNow(), ...captionsNow()]; return L.filter((x) => s.picked.includes(x.id)) }
/** Cuts what is selected and lies under the playhead. With nothing selected: the picture there. */
export async function split(at: number) {
  const under = (x: Placed) => at > x.start && at < x.end, L = chosen().filter(under), X = L.length ? L : placedNow().filter((x) => x.track === "main" && under(x))
  if (!X.length) return false
  const old = ids(), ok = await edit(...X.map((x) => ({ do: "split" as const, id: x.id, at })))
  if (ok) pickNew(old)
  return ok
}
export const canSplit = (L: Placed[], picked: readonly string[], at: number) => { const under = (x: Placed) => at - x.start >= 3 && x.end - at >= 3; return L.some((x) => under(x) && picked.includes(x.id)) || (!L.some((x) => picked.includes(x.id) && at > x.start && at < x.end) && L.some((x) => x.track === "main" && under(x))) }
export async function remove() {
  const L = s.picked
  if (!L.length) return
  pick([])
  await edit({ do: "delete", ids: [...L] })
}
export async function duplicate() {
  if (!s.picked.length) return
  const old = ids()
  if (await edit({ do: "duplicate", ids: [...s.picked] })) pickNew(old)
}
/** Shows what a change will look like, for as long as the hand holds it. `null`: nothing after all. */
export function sketch(look: Look | null, items: readonly string[] = s.picked) {
  const t = timeline()
  if (t) setEditor({ draft: look && drafted(t.items, { do: "set", ids: [...items], ...look }) })
}
/** Shows values the hand holds, whether they change over time or not. */
export function hold(held: Values, items: readonly string[] = s.picked) {
  const t = timeline()
  if (t) setEditor({ draft: t.items.map((x) => (items.includes(x.id) ? { ...x, held: { ...x.held, ...held } } : x)) })
}
/** Sets values at a picture of the video: as a point where they change already, for all of the item where they do not. */
export function put(L: Placed[], values: Values, at: number, clock: PlayClock) {
  const [x, more] = L, own = Object.entries(values), moves = own.filter(([k]) => !more && x?.keys?.[k as keyof Values]), still = own.filter(([k]) => more || !x?.keys?.[k as keyof Values])
  if (!x) return
  // the point is where the playhead is, so the hand sees what it did
  if (moves.length && Math.floor(clock.t * FPS + 0.001) !== at) clock.mentions((at + 0.02) / FPS)
  void edit(...(moves.length ? [{ do: "key" as const, id: x.id, at, ...Object.fromEntries(moves) }] : []), ...(still.length ? [{ do: "set" as const, ids: L.map((y) => y.id), ...Object.fromEntries(still) }] : []))
}
/** Writes something on the picture at the playhead, and lets the user type right away. */
export async function addText(at: number, total: number, words: string, style: string) {
  const length = 3 * FPS, start = Math.max(0, Math.min(at, total - SHORTEST_TEXT)), old = ids()
  if (!(await edit({ do: "add_text", start, length: Math.max(SHORTEST_TEXT, Math.min(length, total - start)), style, words }))) return
  pickNew(old)
  setEditor({ typing: s.picked[0] ?? null })
}
/** Puts an object on the picture at the playhead. */
export async function addShape(at: number, total: number, look: Look) {
  const length = 3 * FPS, start = Math.max(0, Math.min(at, total - SHORTEST_TEXT)), old = ids()
  if (await edit({ do: "add_shape", start, length: Math.max(SHORTEST_TEXT, Math.min(length, total - start)), ...look })) pickNew(old)
}
/** Changes what lies on top of what. */
export const order = (to: "forward" | "backward" | "front" | "back") => { const L = chosen().filter((x) => x.track === "layer"); if (L.length) void edit({ do: "order", ids: L.map((x) => x.id), to }) }
export const set = (look: Look) => edit({ do: "set", ids: [...s.picked], ...look })
/** Moves the selected item one place or, for a sound, some pictures. */
export function nudge(direction: 1 | -1, pictures: number) {
  const [x, more] = chosen()
  if (!x || more) return
  if (x.track !== "main") return void edit({ do: "move", id: x.id, start: Math.max(0, (x.line ? seenFrom(x.id) : x.start) + direction * pictures) })
  const main = placedNow().filter((y) => y.track === "main"), i = main.findIndex((y) => y.id === x.id) + direction
  if (i >= 0 && i < main.length) void edit({ do: "move", id: x.id, index: i })
}
/** Makes the selected item, or the picture under the playhead, start or end at the playhead. */
export function trimTo(edge: "start" | "end", at: number) {
  const [x] = [...chosen(), ...placedNow().filter((y) => y.track === "main")].filter((y) => at > y.start && at < y.end)
  if (!x) return
  if (x.line) return void edit(pulled(x, edge, edge === "end" ? at - x.end : at - x.start))
  void edit({ do: "trim", id: x.id, ...(isStillLayer(x) ? { from: 0, start: edge === "end" ? x.start : at, length: edge === "end" ? at - x.start : x.end - at } : edge === "end" ? { from: x.from, length: at - x.start } : { from: x.file.frames ? x.from + (at - x.start) : 0, length: x.end - at }) })
}
/** Where a caption begins for the server: its first picture, also when a cut hides that one. */
export const seenFrom = (id: string) => { const x = captionsNow().find((y) => y.id === id); return x ? x.start - Math.round((x.line!.from - x.from) / x.line!.speed) : 0 }

// ---- captions
/** What a change of these captions is for: all of them, unless the user wants only some. */
export const captionTargets = (picked: readonly string[] = s.picked) => { const L = captionItems(timeline()); return (s.together || !L.some((x) => picked.includes(x.id)) ? L : L.filter((x) => picked.includes(x.id))).map((x) => x.id) }
export const makeCaptions = (again = false) => { showTab("captions"); return send(() => ({ do: "make_captions", again })) }
export const hearWords = () => { showTab("words"); return send(() => ({ do: "hear_words" })) }
export const cutWords = (ranges: { start: number; end: number }[]) => edit({ do: "cut_words", ranges })
export const fixWords = (fixes: { media: string; at: number; was: string; text: string }[]) => edit({ do: "fix_words", fixes })
export const stopCaptions = () => work("timeline", { do: "stop_captions" })
export const removeCaptions = () => { pick([]); return edit({ do: "delete", ids: captionItems(timeline()).map((x) => x.id) }) }

/** The place on the main track for something that is put in at this picture: before or after the item there, whichever is nearer. */
export function indexAt(L: Placed[], at: number, without = "") {
  const main = L.filter((x) => x.track === "main" && x.id !== without), i = main.findIndex((x) => at < (x.start + x.end) / 2)
  return i < 0 ? main.length : i
}
