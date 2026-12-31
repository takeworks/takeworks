// Manual edits on the picture in Studio. Each change shows right away in the video frame, is sent to the server after a beat, and can be undone.
// This list is a separate layer on top of the agent's version (crates/takeworks-page), so it costs no agent turns.
import { useSyncExternalStore } from "react"
import { notify, read, send, receiveVideo } from "./store"
import type { ManualEdit, PictureItem, Video } from "./types"
import { did } from "./page"
import { isInScene, movedNow, withPoints } from "./thing-points"
import { $t } from "./i18n"

export interface Box { x: number; y: number; w: number; h: number }
interface Store { id: string; L: ManualEdit[]; item: PictureItem | null; box: Box | null; lost: string[]; undo: ManualEdit[][]; redo: ManualEdit[][]; /** right panel: scene list or manual edit */ open: boolean }
const BLANK: Store = { id: "", L: [], item: null, box: null, lost: [], undo: [], redo: [], open: false }
let s = BLANK
const transcribe = new Set<() => void>(), subscribe = (f: () => void) => (transcribe.add(f), () => void transcribe.delete(f))
const patch = (d: Partial<Store>) => { s = { ...s, ...d }; transcribe.forEach((f) => f()) }
export const readEdits = () => s
export const useEdits = <T,>(f: (s: Store) => T) => useSyncExternalStore(subscribe, () => f(s))
export const openPanel = (open: boolean) => patch(open ? { open } : (post({ clear: 1 }), { open, item: null, box: null }))

// ---- talking to the video page
let aspect: () => HTMLIFrameElement | null = () => null
const post = (m: unknown) => aspect()?.contentWindow?.postMessage(m, "*")
export const linkFrame = (f: () => HTMLIFrameElement | null) => { aspect = f }
let missed: (() => void) | undefined
/** miss: called when nothing that can be edited is under the point. */
export const pickAt = (x: number, y: number, after = false, miss?: () => void) => { missed = miss; post({ pick: { x, y, after } }) }
export const pickItem = (i: string) => post({ find: i })
/** Selects a thing that is known by its place on the page. */
export const pickThing = (m: PictureItem) => post({ choose: m.k === "3d" ? "3d" : { p: m.p, g: m.g, d: m.d, /** its row knows the whole scene, the page only this moment */ fills: m.fills } })
export const pickParent = () => post({ parent: 1 })
export const deselect = () => { post({ clear: 1 }); if (s.item) patch({ item: null, box: null }) }
addEventListener("message", (e) => {
  const k = aspect(), d = e.data
  if (!k || e.source !== k.contentWindow || !d || typeof d !== "object") return
  if (d.ready) { post({ edits: s.L }); if (s.item) patch({ item: null, box: null }) }
  if ("item" in d && missed) { const f = missed; missed = undefined; if (!d.item || d.item.k === "3d") { f(); d.item = null } }
  if ("item" in d) patch(d.item ? { item: { ...d.item, i: d.item.i || "m" + Date.now().toString(36) }, box: d.item.r ?? null, open: true } : { item: null, box: null })
  if ("box" in d && s.item) patch({ box: d.box, item: { ...s.item, ng: d.ng, at: d.at, long: d.long, pose: d.pose } })
  if (Array.isArray(d.lost) && d.lost.join() !== s.lost.join()) patch({ lost: d.lost })
})

// ---- saving
let savedV = 0, timer = 0, current = false, busy = false
/** The server's list that ours was made from. With it another window's changes are kept. */
let base: ManualEdit[] = []
const isMore = (a: ManualEdit[], b: ManualEdit[]) => a.some((x) => !b.some((y) => y.i === x.i))
const save = () => { clearTimeout(timer); busy = true; timer = window.setTimeout(flush, 450) }
async function flush() {
  if (current) return save()
  const { id, L } = s
  current = true; busy = false
  try {
    const p = await send<Video>(`${id}/edits`, { edits: L, base }), now = p.manual_edits ?? []
    if (s.id === id) base = busy ? L : now
    if (s.id === id && !busy) { savedV = p.v; const others = isMore(now, L); patch({ L: now, ...(others ? { undo: [], redo: [] } : {}) }); if (others) post({ edits: now }); receiveVideo(p) }
  } // the server reorders the items, take it back so we don't think someone else just edited
  catch (e) { notify((e as Error).message); const p = read().p; if (p?.id === s.id && !busy) { base = p.manual_edits ?? []; patch({ L: base, undo: [], redo: [] }); post({ edits: s.L }) } }
  finally { current = false }
}
/** On switching pages or clicking export right after editing: send the rest of what is unsaved. */
export const saveNow = async () => { while (current) await new Promise((r) => setTimeout(r, 40)); if (busy) { clearTimeout(timer); await flush() } }

/** Another video opened while something was not saved yet. */
async function finish(id: string, edits: ManualEdit[], from: ManualEdit[]) {
  clearTimeout(timer); busy = false
  while (current) await new Promise((r) => setTimeout(r, 40))
  await send(`${id}/edits`, { edits, base: from }).catch((e: Error) => notify(e.message))
}

/** The open video just changed: take the server's list, unless we have changes not yet sent. */
export function receiveEdits(p: Video) {
  if (p.id !== s.id) { if (busy) void finish(s.id, s.L, base); savedV = 0; base = p.manual_edits ?? []; s = { ...BLANK, id: p.id, L: p.manual_edits ?? [] }; transcribe.forEach((f) => f()); return }
  if (!busy && !current && p.v >= savedV && JSON.stringify(p.manual_edits ?? []) !== JSON.stringify(s.L)) { base = p.manual_edits ?? []; patch({ L: p.manual_edits ?? [], undo: [], redo: [] }); post({ edits: s.L }) }
}

let merged = "", at = 0
/** g: consecutive changes with the same name (dragging, typing) are merged into one undo. */
function swap(L: ManualEdit[], g = "") {
  const joined = !!g && g === merged && Date.now() - at < 900
  merged = g; at = Date.now()
  if (!joined) did("picture")
  patch({ L, redo: [], ...(joined ? {} : { undo: [...s.undo.slice(-80), s.L] }) })
  post({ edits: L }); save()
}
const BASE_FIELDS = ["i", "k", "p", "g", "l", "d", "v", "n", "c", "label"] as const
/** Subtitles: the style applies to every sentence (code "cap"), only the text changes for the selected sentence. */
export const codeOf = (m: PictureItem, k?: string) => (m.k === "captions" && k !== "t" ? "cap" : m.k === "captions" && m.i === "cap" ? "cap" : m.i)
/** Can it be moved, turned and hidden by hand? */
export const isFixed = (m: Pick<PictureItem, "k" | "ground">) => m.k === "3d" || !!m.ground
/** Do both mean the same thing on the page? */
export const samePlace = (a: Pick<PictureItem, "i" | "p">, b: Pick<PictureItem, "i" | "p">) => (!!a.i && a.i === b.i) || (!!a.p && a.p.join("/") === b.p?.join("/"))
/** What was changed on a thing from a row, which may not have a code yet. */
export const editOf = (L: ManualEdit[], m: PictureItem) => (m.k === "captions" ? L.find((o) => o.i === "cap") : L.find((o) => o.i !== "cap" && samePlace(o, m)))
export const currentEdit = (L: ManualEdit[], m: PictureItem, k?: string) => L.find((o) => o.i === codeOf(m, k))
/** What says how a thing looks beyond its color, font and place. */
export const STYLE = ["weight", "italic", "upper", "spacing", "leading", "outline", "outline_width", "plate", "shadow", "border", "border_width", "blur", "light", "contrast", "saturation", "mirror_x", "mirror_y"] as const
const EMPTY = (o: ManualEdit) => !["x", "y", "s", "r", "o", "keys", "b", "t", "m", "f", "a", "u", "hidden", "cs", ...STYLE].some((k) => o[k as keyof ManualEdit] != null)
export function manual_edits(d: Partial<ManualEdit>, g = "", other?: PictureItem) {
  const m = other ? { ...other, i: editOf(s.L, other)?.i ?? (s.item && samePlace(s.item, other) ? s.item.i : "m" + Date.now().toString(36)) } : s.item
  if (!m || m.k === "3d") return
  if (read().p?.running) return notify($t`The agent is working. Edit once it’s done`)
  if (read().p?.review) return notify($t`Keep or discard the edit first`)
  if (m.ground && Object.keys(d).some((k) => k !== "cs" && d[k as keyof ManualEdit] != null)) return // hiding or moving it would take everything along
  const i = codeOf(m, Object.keys(d)[0]), old = s.L.find((o) => o.i === i)
  const next = withPoints(old, m, d)
  if (next !== d && !isInScene(m)) return notify($t`Put the playhead on this scene to change how it moves`)
  const origin = i === "cap" ? { i, k: "captions" as const, label: "" } : Object.fromEntries(BASE_FIELDS.flatMap((k) => (m[k] ? [[k, m[k]]] : [])))
  const o = { ...origin, ...old, ...next } as ManualEdit
  if (!o.x) delete o.x; if (!o.y) delete o.y
  for (const k in o) if (o[k as keyof ManualEdit] == null) delete o[k as keyof ManualEdit]
  swap(EMPTY(o) ? s.L.filter((x) => x.i !== i) : old ? s.L.map((x) => (x.i === i ? o : x)) : [...s.L, o], g && g + i)
}
export const dropEdit = (i: string) => { if (!read().p?.running && !read().p?.review) swap(s.L.filter((o) => o.i !== i)) }
export const resetItem = (m: PictureItem) => { if (!read().p?.running && !read().p?.review) swap(s.L.filter((o) => o.i !== m.i && (m.k !== "captions" || o.i !== "cap"))) }
function steps(started: "undo" | "redo", toward: "undo" | "redo") {
  const L = s[started].at(-1)
  if (!L || read().p?.running || read().p?.review) return
  merged = ""
  patch({ L, [started]: s[started].slice(0, -1), [toward]: [...s[toward], s.L] })
  post({ edits: L }); save()
}
export const undoEdit = () => steps("undo", "redo")
export const redoEdit = () => steps("redo", "undo")
/** Where the selected thing is by hand, at the picture that is seen. */
export const handNow = (m: PictureItem, L = s.L) => { const o = currentEdit(L, m); return { x: movedNow(o, m, "x"), y: movedNow(o, m, "y"), s: movedNow(o, m, "s") } }
/** Move by the video's pixels. If the item is inside a scaled or rotated frame, convert to that frame's units. */
export function change(started: { x: number; y: number }, dx: number, dy: number, g = "drag") {
  const n = s.item?.ng ?? [1, 0, 0, 1]
  manual_edits({ x: Math.round((started.x + n[0]! * dx + n[2]! * dy) * 10) / 10, y: Math.round((started.y + n[1]! * dx + n[3]! * dy) * 10) / 10 }, g)
}
const SHAPES: Record<string, string> = { rect: $t`Rectangle`, circle: $t`Circle`, ellipse: $t`Circle`, line: $t`Line`, path: $t`Drawing`, polygon: $t`Drawing`, polyline: $t`Drawing`, g: $t`Drawing`, svg: $t`Drawing`, video: $t`Film` }
/** A name so the reader understands what is selected. */
export function itemName(m: Pick<PictureItem, "k" | "label" | "g" | "fills" | "called" | "ground" | "haze">): string {
  if (m.called) return m.called
  const n = m.label ? ` “${m.label}”` : ""
  return m.k === "text" ? $t`Text` + n : m.k === "captions" ? $t`Captions` : m.k === "picture" ? $t`Photo` : m.k === "3d" ? $t`Scene picture` : m.haze ? (m.haze === "glow" ? $t`Glow` : $t`Shade`) : m.fills || m.ground ? $t`Background` : (SHAPES[m.g ?? ""] ?? $t`Object`)
}
