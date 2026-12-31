// The timeline of a video edited by hand. The hand sees at once what it does, the server gets it when the hand lets go.
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent as Press } from "react"
import { flushSync } from "react-dom"
import { captionParts } from "@/lib/captions"
import { edit, editor, indexAt, pick, retry, seenFrom, setEditor, use, useEditor, type Carried } from "@/lib/editor"
import { clamp, mmss, serverText } from "@/lib/format"
import { canLie, isFree, topRow, type Row } from "@/lib/layers"
import { pointsOf } from "@/lib/moves"
import { useTime, type PlayClock } from "@/lib/playback-clock"
import { pageEffects, sceneOf, speechEdges, spoken, type Drawn, type Effect, type Spoken } from "@/lib/page"
import { isOf } from "@/lib/notes"
import { useStore } from "@/lib/store"
import { deselect } from "@/lib/edits"
import { PARTS, PartHead, useParts } from "./page-sound"
import { drafted, edges, FPS, lengthOf, levelOf, moving, nameOf, placed, pulled, rows, snap, speedName, stamp, trimmed, type Command, type Placed, type TrackName } from "@/lib/timeline"
import type { ChangeKind } from "@/lib/review"
import type { Note, Video } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { Icon, type IconName } from "../icon"
import { RangeArea, type Head } from "../range"
import { InsideRows, LookInside, useInside } from "./inside"
import { ItemArt } from "./item-art"
import { Points } from "./points"
import { canCross, CutButton } from "./transition"
import { isLocked } from "./scenes"
import { PageSounds, SaidRow } from "./said"
import { fitted, LEAST, type Stretch } from "./use-stretch"

/** Pixels both parts of a cut need, else the buttons on the cuts lie over each other. */
const CUT_ROOM = 24
const LABEL = 152, REACH = 8, MOVED = 4, MAIN = 60, SOUND = 32, LAYER = 26, TEXT = 24, WORDS = 22, HITS = 18, GAP = 4, PIECE = 512
export const NAMES: Record<TrackName, string> = { layer: $t`Layer`, captions: $t`Captions`, main: $t`Video|track`, music: $t`Music`, effects: $t`Effects|sound` }
/** The person's own effects, where the scenes have some too. */
const ADDED = $t`Added effects`
/** What an item is, in a word. */
export const kindOf = (x: Placed) => (x.track !== "layer" ? NAMES[x.track] : x.text ? $t`Text|track` : x.shape ? $t`Object|look` : x.file.kind === "image" ? $t`Photo` : x.file.kind === "video" ? NAMES.main : NAMES.layer)
/** The one on top is where it is on the picture: over everything else. */
const TRACKS: TrackName[] = ["captions", "layer", "main", "music", "effects"]
const ICONS = { layer: "layers", captions: "captions", main: "shortcut", music: "music", effects: "stream0" } as const
/** How high an item is. */
const HIGH: Record<TrackName, number> = { layer: LAYER, captions: TEXT, main: MAIN, music: SOUND, effects: SOUND }
/** Steps of the ruler, in pictures: single ones, half seconds, seconds, minutes. */
const STEPS = [1, 2, 5, 15, 30, 60, 150, 300, 450, 900, 1800, 3600, 9000, 18000]
/** Pixels for one picture when it is closest: wide enough to grab. */
const CLOSEST = 80
/** How the timeline is looked at. It stays while Chat is open. Null: everything fits. */
export interface Sight { zoom: number | null; scroll: number }

/** A click on an item. Without a pointer, `detail` is 0. */
type Click = { shiftKey: boolean; metaKey: boolean; ctrlKey: boolean; clientX: number; detail: number }
interface Drag { id: string; kind: "move" | "start" | "end"; x: number; y: number; scroll: number; from: Placed; moved: boolean; command: Command | null }
/** Where a file from the panel would go. */
export type Drop = { track: TrackName; index?: number; start: number; length: number } & Partial<Row>

export interface TracksHandle { zoomBy: (by: number) => void; /** 0: the whole video, 1: single pictures */ zoomLevel: (v: number) => void; fit: () => void; dropAt: (c: Carried, x: number, y: number, free: boolean) => Drop | null }

/** What a change did to an item, as it is written on it. */
export const MARKS: Record<ChangeKind, string> = { added: $t`Added`, removed: $t`Removed`, moved: $t`Moved`, trimmed: $t`Trimmed`, changed: $t`Changed|item` }

export function Tracks({ p, clock, handle, review, drawn, isApart, sight, slider, area, ask }: { /** the server looked for the parts of the page's sound */ isApart: boolean; /** what the scenes of the page look and sound like */ drawn: Map<string, Drawn>; sight: Sight; /** shows how close it is */ slider: { current: HTMLInputElement | null }; /** the stretch from A to B */ area: { range: Stretch | null; set: (r: Stretch | null) => void; ask?: () => void }; ask?: (x: number, y: number, n: Note) => void; p: Video; clock: PlayClock; handle: { current: TracksHandle | null }; /** a change waits for a yes, so nothing can be moved */ review?: { isBefore: boolean; marks: Map<string, ChangeKind> } }) {
  const t = p.timeline!, draft = useEditor((s) => s.draft), picked = useEditor((s) => s.picked)
  const box = useRef<HTMLDivElement>(null), head = useRef<HTMLDivElement>(null), drag = useRef<Drag | null>(null)
  const [held, setHeld] = useState<{ command: Command; id: string; /** pixels away from its place, while it is moved */ shift: number; /** pixels that it and what follows stay away while its start is pulled */ push: number; /** it follows the hand, and this is where it would go. Until then everything keeps its place */ down?: number; to?: Drop } | null>(null), [line, setLine] = useState<number | null>(null), [drop, setDrop] = useState<Drop | null>(null)
  const [wide, setWide] = useState(800), [scroll, setScroll] = useState(sight.scroll), [own, setOwn] = useState(sight.zoom)
  const items = draft ?? t.items
  const L = useMemo(() => placed(t, held && !held.to ? drafted(items, held.command) : items), [t, items, held])
  const total = lengthOf(L), last = L.reduce((n, x) => Math.max(n, x.end), 0), pictured = L.some((x) => x.track === "main")
  // without a zoom of the user's own everything fits. The scale only changes when it has to, never while something is dragged
  const fits = clamp((wide - LABEL - 40) / Math.max(last, 5 * FPS), 0.01, 12), kept = useRef(fits), used = (last * kept.current) / Math.max(1, wide - LABEL)
  const seen = useRef(wide)
  if (!held && !drop && (used > 1 || used < 0.4 || seen.current !== wide)) { kept.current = fits; seen.current = wide }
  const zoom = own ?? kept.current, live = useRef({ zoom, L, scroll }); live.current = { zoom, L, scroll }
  const music = rows(L.filter((x) => x.track === "music")), effects = rows(L.filter((x) => x.track === "effects")), over = topRow(items), ROW = LAYER + 2, lane = (x: Placed) => (x.track === "layer" ? over - (x.row ?? 1) : (x.track === "music" ? music : effects).row.get(x.id) ?? 0)
  const spokenWords = useMemo(() => captionParts(p.captions, items), [p.captions, items]), hasCaptions = spokenWords.length > 0, isShown = (k: TrackName) => (k === "layer" ? over > 0 : k === "captions" ? hasCaptions : true)
  // what is said in the scenes an agent drew, so that no word is cut in half by accident
  const sentences = p.by_hand ? undefined : p.sentences
  const said = useMemo(() => (sentences?.length ? spoken(L, sentences) : []), [L, sentences]), hits = useMemo(() => (p.sound_effects?.length ? pageEffects(L, p.sound_effects) : []), [L, p.sound_effects]), parts = useParts(p, isApart, !!review?.isBefore), hasWhole = !!parts?.includes("whole"), says = hasWhole ? SOUND : WORDS, words = sentences?.length || hasWhole || parts?.includes("voice") ? says + GAP : 0, clicks = hits.length || parts?.includes("effects") ? HITS + GAP : 0, saidNow = useRef(said); saidNow.current = said
  const inside = useInside(p, !!review, clock), opened = inside.count ? inside.count * ROW - 2 + GAP : 0
  const high = { layer: over ? over * ROW - 2 : 0, captions: TEXT, main: MAIN, music: music.count * (SOUND + 2) - 2, effects: effects.count * (SOUND + 2) - 2 }
  const lines = 24 + (hasCaptions ? TEXT + GAP : 0), first = lines + (over ? high.layer + GAP : 0), under = first + MAIN + GAP + opened + words, after = under + high.music + GAP
  const top = { layer: lines, captions: 24, main: first, music: under, /** the effects in the scenes, 0 without any */ hits: clicks && after, effects: after + clicks }
  /** A part of the page's sound that can be set. Until it is known which ones there are, and for what is only in the finished mix, it has just its name. */
  const partHead = (k: "voice" | "effects") => { const part = parts?.includes(k) ? k : k === "voice" && hasWhole ? "whole" : null; return part ? <PartHead part={part} L={L} canChange={!review} /> : <span className="heName"><i><Icon n={k === "voice" ? "chat" : "stream0"} /></i><span>{PARTS[k]}</span></span> }, isSilent = (k: "voice" | "effects") => levelOf(L, hasWhole ? "whole" : k).silent
  const full = Math.max(wide, LABEL + Math.max(last, 0) * zoom + 160)

  useLayoutEffect(() => { const e = box.current!, o = new ResizeObserver(() => setWide(e.clientWidth)); setWide(e.clientWidth); o.observe(e); return () => o.disconnect() }, [])
  useLayoutEffect(() => { const e = box.current!; e.scrollLeft = sight.scroll; e.scrollTop = top.main + MAIN + 8 - e.clientHeight }, []) // many rows of layers do not hide the main one
  useLayoutEffect(() => { // what was opened comes into view, and the scene stays there with it
    const e = box.current!, low = top.main + MAIN + GAP + opened + 8 - e.clientHeight
    if (opened && low > e.scrollTop) e.scrollTop = Math.min(low, top.main - 28)
  }, [opened])
  sight.zoom = own
  const pictureAt = (x: number) => (x - box.current!.getBoundingClientRect().left + box.current!.scrollLeft - LABEL) / live.current.zoom
  /** Changes the scale around a place in the window that stays where it is. */
  const zoomTo = (to: number, around?: number) => {
    const e = box.current!, z = clamp(to, Math.min(fits, CLOSEST), CLOSEST), r = e.getBoundingClientRect(), now = LABEL + clock.t * FPS * live.current.zoom - e.scrollLeft
    const px = around !== undefined ? around - r.left : now > LABEL && now < e.clientWidth ? now : e.clientWidth / 2, at = (px + e.scrollLeft - LABEL) / live.current.zoom
    const left = Math.max(0, LABEL + at * z - px)
    flushSync(() => { setOwn(z); setScroll(Math.floor(left / 128) * 128) }) // what comes into view is drawn before anything moves
    e.scrollLeft = left
  }
  const reach = Math.log(CLOSEST / Math.min(fits, CLOSEST)) || 1 // every bit of the slider makes it closer by the same factor
  useLayoutEffect(() => { const e = slider.current; if (!e) return; const v = String(Math.round((clamp(Math.log(zoom / fits), 0, reach) / reach) * 1000)); if (e.value !== v) e.value = v; e.style.setProperty("--v", `${+v / 10}%`) })
  useEffect(() => { // pinching, or the wheel with Cmd or Ctrl
    const e = box.current!, f = (w: WheelEvent) => { if (!w.ctrlKey && !w.metaKey) return; w.preventDefault(); zoomTo(live.current.zoom * Math.exp(-w.deltaY / 180), w.clientX) }
    e.addEventListener("wheel", f, { passive: false })
    return () => e.removeEventListener("wheel", f)
  })

  // ---- the playhead
  /** To the picture that is under this place, the one the ruler names. */
  const seek = (picture: number) => clock.mentions((clamp(Math.floor(picture + 0.001), 0, Math.max(0, lengthOf(live.current.L) - 1)) + 0.02) / FPS)
  useTime(clock, () => {
    const x = LABEL + clock.t * FPS * zoom, e = box.current
    head.current?.style.setProperty("transform", `translateX(${x}px)`)
    head.current?.setAttribute("aria-valuenow", String(Math.floor(clock.t * FPS)))
    head.current?.setAttribute("aria-valuetext", stamp(clock.t * FPS))
    if (e && clock.current && !clock.drag && !drag.current && (x > e.scrollLeft + e.clientWidth - 24 || x < e.scrollLeft + LABEL)) e.scrollLeft = x - LABEL - 40
  })
  const scrub = (e: Press) => {
    if (e.button || !last) return
    const on = clock.current, target = e.currentTarget as HTMLElement
    target.setPointerCapture(e.pointerId)
    clock.drag = true
    clock.a.pause()
    // it clicks to where a sentence starts or ends, so that a cut there keeps every word whole
    // where the hand comes down it goes to exactly that picture
    const to = (m: { clientX: number; metaKey: boolean; ctrlKey: boolean }, isFirst = false) => {
      const at = pictureAt(m.clientX), s = isFirst || m.metaKey || m.ctrlKey ? null : snap([at], saidNow.current.flatMap((x) => [x.start, x.end]), 5 / live.current.zoom)
      setLine(s?.line ?? null); seek(s?.line ?? at)
    }
    to(e, true)
    const X = e.clientX
    let pulls = false
    const go = (m: PointerEvent) => { if (pulls ||= Math.abs(m.clientX - X) > 2) to(m) }, end = () => { clock.drag = false; setLine(null); target.removeEventListener("pointermove", go); target.removeEventListener("lostpointercapture", end); if (on) clock.running() }
    target.addEventListener("pointermove", go); target.addEventListener("lostpointercapture", end)
  }

  // ---- moving and trimming
  /** The row under the hand. Between two rows, and where something else lies already, a new one is made. `null`: the main row or below. */
  const rowAt = (clientY: number, all: Placed[], start: number, length: number, id = ""): Row | null => {
    const e = box.current!, y = e.scrollTop + clientY - e.getBoundingClientRect().top
    if (y >= top.main - GAP) return null
    if (!over || y < top.layer) return { row: over, isNew: true }
    const i = Math.min(over - 1, Math.floor((y - top.layer) / ROW)), row = over - i, within = y - top.layer - i * ROW
    if (within < 5) return { row, isNew: true }
    if (within > LAYER - 5) return { row: row - 1, isNew: true }
    return { row, isNew: !isFree(all, row, start, start + length, id) }
  }
  const swallow = useRef(false) // the click after a drag selects nothing
  const press = (e: Press, x: Placed, kind: Drag["kind"]) => {
    if (e.button || drag.current) return
    if (review) return scrub(e)
    e.stopPropagation()
    swallow.current = false
    if (x.locked) return
    ;(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId)
    drag.current = { id: x.id, kind, x: e.clientX, y: e.clientY, scroll: box.current!.scrollLeft, from: x, moved: false, command: null }
  }
  const pull = (e: { clientX: number; clientY: number; metaKey: boolean; ctrlKey: boolean }) => {
    const d = drag.current
    if (!d) return
    hand.current.at = { clientX: e.clientX, clientY: e.clientY, metaKey: e.metaKey, ctrlKey: e.ctrlKey }
    const px = e.clientX - d.x + box.current!.scrollLeft - d.scroll
    if (!d.moved && Math.hypot(px, e.clientY - d.y) < MOVED) return
    if (!d.moved) { d.moved = true; clock.a.pause(); if (!editor().picked.includes(d.id)) pick([d.id]) }
    const z = live.current.zoom, all = placed(t, items), at = [...edges(all, [d.id], Math.round(clock.t * FPS)), ...saidNow.current.flatMap((s) => [s.start, s.end])], reach = e.metaKey || e.ctrlKey ? 0 : REACH / z, x = d.from
    let by = Math.round(px / z), shown: number | null = null
    if (d.kind === "move" && x.track === "main") {
      const others = all.filter((y) => y.track === "main" && y.id !== x.id), middle = pictureAt(e.clientX)
      if (others.length && canLie(x.file.kind) && rowAt(e.clientY, all, x.start, x.length)) return lie(d, all, x.start + by, at, reach, e.clientY, "layer")
      let sum = 0, index = 0
      for (const y of others) { if (middle < sum + y.length / 2) break; sum += y.length; index++ }
      d.command = { do: "move", id: x.id, index }
      const now = placed(t, drafted(items, d.command)).find((y) => y.id === x.id)!
      setHeld({ command: d.command, id: x.id, shift: x.start * z + px - now.start * z, push: 0 })
      return
    }
    if (d.kind === "move" && x.track === "layer") return lie(d, all, x.start + by, at, reach, e.clientY)
    if (d.kind === "move") {
      const s = reach ? snap([x.start + by, x.end + by], at, reach) : null
      if (s && x.start + by + s.by >= 0) { by += s.by; shown = s.line }
      const start = Math.max(0, x.start + by), y = e.clientY - box.current!.getBoundingClientRect().top + box.current!.scrollTop
      d.command = x.line ? { do: "move", id: x.id, start: Math.max(0, seenFrom(x.id) + start - x.start) } : { do: "move", id: x.id, start, track: y < (top.hits || top.effects) - GAP / 2 ? "music" : "effects" }
    } else {
      // what follows on the main track moves along, so there is nothing of it to click into
      const edge = d.kind, still = x.track === "main" ? [...edges(all.filter((y) => y.track !== "main" || y.start < x.start), [d.id], Math.round(clock.t * FPS)), ...speechEdges(x, sentences ?? [])] : at
      const s = reach ? snap([(edge === "start" ? x.start : x.end) + by], still, reach) : null
      if (s) by += s.by
      const cut = x.line ? null : trimmed(x, edge, by)
      if (!cut) { d.command = pulled(x, edge, by); setHeld({ command: d.command, id: x.id, shift: 0, push: 0 }); return setLine(s?.line ?? null) }
      if (s && (edge === "end" ? x.start + cut.length : cut.start ?? x.start + cut.from - x.from) === s.line) shown = s.line
      d.command = { do: "trim", id: x.id, ...cut }
      if (x.file.kind === "video" || x.track === "main") setEditor({ peek: { item: x, picture: edge === "start" ? cut.from : cut.from + cut.length - 1 } }) // of a scene that is longer than it was drawn, its last one
    }
    // the edge stays under the hand. The gap closes when it lets go
    const push = d.kind === "start" && x.track === "main" && d.command.do === "trim" ? (x.length - d.command.length) * z : 0
    setHeld({ command: d.command, id: x.id, shift: 0, push })
    setLine(shown)
  }
  /** Something that goes from row to row. A photo can also go into the main one. */
  const lie = (d: Drag, all: Placed[], wanted: number, at: number[], reach: number, y: number, track?: "layer") => {
    const x = d.from, z = live.current.zoom, s = reach ? snap([wanted, wanted + x.length], at, reach) : null, start = Math.max(0, wanted + (s?.by ?? 0)), onMain = all.filter((i) => i.track === "main")
    const move = { shift: (start - x.start) * z, down: y - d.y, push: 0, id: x.id }
    let row = rowAt(y, all, start, x.length, x.id)
    if (!row && x.media && !onMain[0]?.locked) {
      const index = indexAt(all, start + x.length / 2), command = { do: "move" as const, id: x.id, track: "main" as const, index }
      d.command = command; setLine(null)
      return setHeld({ ...move, command, to: { track: "main", index, start: onMain[index]?.start ?? onMain.at(-1)?.end ?? 0, length: x.length } })
    }
    row ??= over && isFree(all, 1, start, start + x.length, x.id) ? { row: 1, isNew: false } : { row: 0, isNew: true }
    d.command = { do: "move", id: x.id, start, track, row: row.row, ...(row.isNew && { new_row: true }) }
    setHeld({ ...move, command: d.command, to: { track: "layer", start, length: x.length, ...row } })
    setLine(s && start === wanted + s.by ? s.line : null)
  }
  const release = (cancelled: boolean) => {
    const d = drag.current
    if (!d) return
    drag.current = null
    if (d.moved && d.command && !cancelled) void edit(d.command)
    setHeld(null); setLine(null); setEditor({ peek: null })
    swallow.current = d.moved
  }
  const hand = useRef({ pull, at: { clientX: 0, clientY: 0, metaKey: false, ctrlKey: false } }); hand.current.pull = pull
  const letGo = useRef(release); letGo.current = release
  useEffect(() => { // near an edge the timeline moves by itself, for as long as the hand stays there
    if (!held) return
    let frame = 0
    const go = () => {
      const e = box.current!, r = e.getBoundingClientRect(), x = hand.current.at.clientX, by = x > r.right - 36 ? x - r.right + 36 : x < r.left + LABEL + 20 ? x - r.left - LABEL - 20 : 0, before = e.scrollLeft + e.scrollTop
      const y = hand.current.at.clientY, up = y > r.bottom - 14 ? y - r.bottom + 14 : y < r.top + 26 ? y - r.top - 26 : 0
      if (by) e.scrollLeft += clamp(by / 3, -16, 16)
      if (up && drag.current?.kind === "move") e.scrollTop += clamp(up / 3, -8, 8)
      if (e.scrollLeft + e.scrollTop !== before) hand.current.pull(hand.current.at)
      frame = requestAnimationFrame(go)
    }
    frame = requestAnimationFrame(go)
    return () => cancelAnimationFrame(frame)
  }, [!!held])
  useEffect(() => { // the window follows the hand: an item that goes to another track is drawn anew there and would lose it
    const a = new AbortController(), o = { signal: a.signal }
    addEventListener("pointermove", (e) => hand.current.pull(e), o)
    addEventListener("pointerup", () => letGo.current(false), o)
    addEventListener("pointercancel", () => letGo.current(true), o)
    return () => a.abort()
  }, [])
  useEffect(() => { // Escape puts everything back
    const esc = (e: globalThis.KeyboardEvent) => { if (e.key === "Escape" && drag.current?.moved) { e.stopPropagation(); e.preventDefault(); letGo.current(true) } }
    addEventListener("keydown", esc, true)
    return () => removeEventListener("keydown", esc, true)
  }, [])
  const click = (e: Click, x: Placed) => {
    if (swallow.current || review) { swallow.current = false; return }
    const more = e.shiftKey || e.metaKey || e.ctrlKey, now = Math.floor(clock.t * FPS + 0.001)
    if (!more && e.detail) { // the playhead goes to exactly the picture under the pointer, also while it plays
      const on = clock.current
      if (on) clock.a.pause()
      seek(clamp(pictureAt(e.clientX), x.start, Math.max(x.start, x.end - 1)))
      if (on) clock.running()
    } else if ((x.track === "layer" || x.line) && !more && (now < x.start || now >= x.end)) { clock.a.pause(); seek(x.start) } // so that it can be seen
    pick(!more ? [x.id] : picked.includes(x.id) ? picked.filter((id) => id !== x.id) : [...picked, x.id])
  }

  // ---- files that come from the panel or from outside
  const carried = useEditor((s) => s.carried)
  const dropAt = (c: Carried, x: number, y: number, free: boolean): Drop | null => {
    const e = box.current!, r = e.getBoundingClientRect()
    if (review || x < r.left || x > r.right || y < r.top || y > r.bottom) return null
    const all = live.current.L, at = Math.max(0, Math.round(pictureAt(x)))
    const row = canLie(c.kind) && all.some((i) => i.track === "main") ? rowAt(y, all, at, c.length) : null
    if (row) { const s = free ? null : snap([at], edges(all, [], Math.round(clock.t * FPS)), REACH / live.current.zoom), start = at + (s?.by ?? 0); return { track: "layer", start, length: c.length, ...rowAt(y, all, start, c.length)! } }
    if (c.kind !== "audio") { const index = indexAt(all, at), main = all.filter((i) => i.track === "main"); return { track: "main", index, start: main[index]?.start ?? main.at(-1)?.end ?? 0, length: c.length } }
    const s = free ? null : snap([at], edges(all, [], Math.round(clock.t * FPS)), REACH / live.current.zoom), under = y - r.top + e.scrollTop
    return { track: c.track ?? (under < (top.hits || top.effects) - GAP / 2 ? "music" : "effects"), start: at + (s?.by ?? 0), length: c.length }
  }
  handle.current = { zoomBy: (by) => zoomTo(live.current.zoom * by), zoomLevel: (v) => zoomTo(fits * Math.exp(reach * v)), fit: () => { kept.current = fits; setOwn(null); box.current!.scrollLeft = 0 }, dropAt }
  useEffect(() => { setDrop(carried ? dropAt(carried, carried.x, carried.y, false) : null) }, [carried])

  // ---- the stretch from A to B, pulled by its ends or moved as it is, and what the ruler says under the hand
  const tip = useRef<HTMLElement>(null)
  const say = (at: number | null, text = "") => { const e = tip.current; if (!e) return; e.hidden = at === null; if (at !== null) { e.style.left = `${LABEL + at * live.current.zoom}px`; e.textContent = text } }
  const pullArea = (e: Press, head: Head | "new") => {
    if (e.button || !last) return
    e.preventDefault(); e.stopPropagation(); clock.a.pause()
    const old = area.range, x0 = pictureAt(e.clientX), a = new AbortController(), o = { signal: a.signal }, end = lengthOf(live.current.L), at = [...edges(live.current.L, [], Math.round(clock.t * FPS)), ...saidNow.current.flatMap((s) => [s.start, s.end])]
    const near = (n: number, free: boolean) => Math.round((!free && snap([n], at, REACH / live.current.zoom)?.line) || n)
    addEventListener("pointermove", (m) => {
      const x = pictureAt(m.clientX), free = m.metaKey || m.ctrlKey
      if (head === "ca" && old) { const start = clamp(near(old.a + x - x0, free), 0, end - (old.b - old.a)); area.set({ a: start, b: start + old.b - old.a }); seek(start); return say(start, stamp(start)) }
      const still = head === "new" ? Math.round(x0) : head === "a" ? old!.b : old!.a, n = clamp(near(x, free), 0, end)
      const next = head === "a" ? { a: Math.min(n, still - LEAST), b: still } : head === "b" ? { a: still, b: Math.max(n, still + LEAST) } : fitted(still, n, end)
      if (next) { area.set(next); seek(n); say(n, stamp(n)) }
    }, o)
    const stop = () => { a.abort(); say(null) }
    addEventListener("pointerup", stop, o); addEventListener("pointercancel", () => { stop(); area.set(old) }, o)
    addEventListener("keydown", (k) => { if (k.key === "Escape") { k.preventDefault(); k.stopPropagation(); stop(); area.set(old) } }, { ...o, capture: true })
  }
  const notes = useStore((s) => s.notes)
  useLayoutEffect(() => { // where the edge or the item is now
    const caption = held && spokenWords.find((y) => y.id === held.id && y.start === drag.current?.from.start)
    if (caption) { const x = heldLine(caption), at = drag.current?.kind === "end" ? x.end : x.start; return say(at, held.command.do === "trim" ? `${stamp(at)}   ${stamp(x.end - x.start)}` : stamp(at)) }
    if (held?.to) return say(held.to.start, stamp(held.to.start))
    const x = held && L.find((y) => y.id === held.id), c = held?.command
    if (!x || !c) return say(null)
    if (c.do === "trim") { const end = drag.current?.kind === "end", at = end ? x.end : x.start + held.push / zoom; say(at, `${stamp(at)}   ${stamp(x.length)}`) } else say(x.start, stamp(x.start))
  }, [held, L])

  const from = held && L.find((x) => x.id === held.id)?.start
  const step = STEPS.find((s) => s * zoom >= (s < FPS ? 76 : 64)) ?? 36000, fine = STEPS.findLast((s) => s < step && step % s === 0 && s * zoom >= 7)
  const inView = (by: number) => { const out: number[] = []; for (let i = Math.max(0, Math.floor((scroll - LABEL) / zoom / by)); i * by * zoom < scroll + wide + 128; i++) out.push(i * by); return out }
  const mark = (n: number) => (step < FPS ? stamp(n) : mmss(n / FPS))
  /** A caption while an edge of it is pulled or while it moves. */
  const heldLine = (x: Placed): Placed => {
    const c = held?.command, d = drag.current?.from
    if (!c || c.do === "set" || !x.line || held?.id !== x.id || d?.start !== x.start) return x
    if (c.do === "move") { const by = (c.start ?? 0) - seenFrom(x.id); return { ...x, start: x.start + by, end: x.end + by } }
    if (c.do !== "trim") return x
    return drag.current?.kind === "start" ? { ...x, start: x.start + Math.round((c.from - x.line.from) / x.line.speed) } : { ...x, end: x.start + Math.round((c.from + c.length - x.line.from) / x.line.speed) }
  }
  /** What cannot be seen is not drawn, except what the hand or the keyboard is on. */
  const isSeen = (x: Placed) => x.id === held?.id || picked.includes(x.id) || (LABEL + x.end * zoom > scroll - wide && LABEL + x.start * zoom < scroll + 2 * wide)

  const target = (d: Drop) => {
    const left = LABEL + d.start * zoom, width = Math.max(8, d.length * zoom)
    if (d.track === "main") return <i className="heInsert" style={{ left, top: top.main - 4, height: MAIN + 8 }} />
    if (d.track !== "layer") return <i className="heHole" style={{ left, width, top: top[d.track], height: SOUND }} />
    const under = top.layer + (over - (d.row ?? 0)) * ROW // the lower edge of the row above
    return d.isNew ? <i className="heInsert" data-new style={{ left, width, top: under - 2 }} /> : <i className="heHole" style={{ left, width, top: under, height: LAYER }} />
  }

  return (<>
    {inside.ask && <LookInside key={`${inside.ask.key} ${inside.ask.look}`} p={p} ask={inside.ask} />}
    <div className="heTracks" ref={box} onScroll={(e) => { const x = Math.floor(e.currentTarget.scrollLeft / 128) * 128; if (x !== scroll) setScroll(x); sight.scroll = e.currentTarget.scrollLeft }} data-held={held ? "" : undefined}>
      <div className="heSheet" style={{ "--he-label": `${LABEL}px`, width: full, height: top.effects + high.effects + 10 } as React.CSSProperties} onPointerDown={(e) => { if (e.button) return; if (e.target === e.currentTarget || (e.target as Element).closest(".heRow")) { if (picked.length || editor().part) pick([]); deselect(); scrub(e) } }}>
        <div className="heRuler" onPointerDown={(e) => { e.stopPropagation(); if (e.shiftKey) pullArea(e, "new"); else scrub(e) }} onPointerMove={(e) => { const n = Math.floor(pictureAt(e.clientX)); if (!e.buttons && !held) say(n >= 0 && n < total ? n : null, stamp(n)) }} onPointerLeave={() => { if (!held && !drag.current) say(null) }}>
          {fine && inView(fine).map((n) => <i key={n} style={{ left: LABEL + n * zoom }} />)}
          {inView(step).map((n) => <span key={n} style={{ left: LABEL + n * zoom }}>{mark(n)}</span>)}
          {area.range && total > 0 && <div className="heArea_" style={{ left: LABEL, width: total * zoom }}><RangeArea d={{ a: area.range.a / FPS, b: area.range.b / FPS }} D={total / FPS} pc={(s) => `${((s * FPS) / total) * 100}%`} lying={pullArea} patch={(d, view) => { area.set(d && { a: Math.round(d.a * FPS), b: Math.round(d.b * FPS) }); if (view !== undefined) seek(Math.round(view * FPS)) }} edit={() => area.ask?.()} /></div>}
          {notes.map((n, i) => isOf(n, "studio") && <b className="nb" key={n.k} data-n={n.k} style={{ left: LABEL + (n.at ?? n.a) * FPS * zoom }}>{i + 1}</b>)}
          <time ref={tip as React.Ref<HTMLTimeElement>} hidden />
        </div>
        {area.range && <i className="heArea" style={{ left: LABEL + area.range.a * zoom, width: (area.range.b - area.range.a) * zoom }} />}
        {TRACKS.filter(isShown).map((k) => (
          <div className="heRow" key={k} data-track={k} style={{ top: top[k], height: high[k] }} role="group" aria-label={k === "effects" && clicks ? ADDED : NAMES[k]}>
            {k !== "layer" ? <RowHead name={k === "effects" && clicks ? ADDED : NAMES[k]} icon={ICONS[k]} L={k === "captions" ? spokenWords : L.filter((x) => x.track === k)} canChange={!review} fold={k === "main" && L.some(inside.canOpen) ? { isOpen: !!inside.media, change: () => inside.toggle(inside.media ? undefined : L.find((x) => x.track === "main" && inside.canOpen(x) && clock.t * FPS < x.end) ?? L.find(inside.canOpen)) } : undefined} /> : Array.from({ length: over }, (_, i) => { const own = L.filter((x) => x.track === k && x.row === over - i); return <RowHead key={i} name={rowName(own)} icon={ROW_ICONS[rowKind(own)] ?? "layers"} L={own} canChange={!review} style={{ height: LAYER, marginBottom: ROW - LAYER }} /> })}
            {k === "captions" ? (held?.to || (!held?.shift && !held?.push)) && spokenWords.filter(isSeen).map((y) => {
              const x = heldLine(y), left = LABEL + x.start * zoom, width = Math.max(3, (x.end - x.start) * zoom - 1), isHeld = held?.id === x.id
              return <Part key={`${x.id} ${y.start}`} x={x} video={p.id} style={{ left, width, top: 0, height: TEXT }} on={picked.includes(x.id)} held={isHeld} trimming={false} late={0} press={press} click={click} mark={review?.marks.get(x.id)} locked={false} art={null} />
            }) : L.filter((x) => x.track === k && isSeen(x)).map((x) => {
              const left = LABEL + x.start * zoom, width = Math.max(4, x.length * zoom - (k === "main" ? 1 : 0)), isHeld = held?.id === x.id
              // drawn in pieces, so that scrolling a little draws nothing again
              const a = clamp(Math.floor((scroll - left) / PIECE) * PIECE, 0, width), b = clamp(Math.ceil((scroll + wide + 128 - left) / PIECE) * PIECE, 0, width)
              return <Part key={x.id} x={x} video={p.id} style={{ left, width, top: k === "main" ? 0 : lane(x) * (HIGH[k] + 2), height: HIGH[k], transform: isHeld && (held.shift || held.down) ? `translate(${held.shift}px,${held.down ?? 0}px)` : held?.push && k === "main" && x.start >= from! ? `translateX(${held.push}px)` : undefined }}
                on={picked.includes(x.id)} held={isHeld} trimming={isHeld && held.command.do === "trim"} late={pictured && x.track !== "main" ? clamp((x.end - Math.max(total, x.start)) / x.length, 0, 1) : 0}
                press={press} click={click} points={held ? null : <Points x={x} list={pointsOf(x)} zoom={zoom} clock={clock} canMove={!review && !x.locked && picked.includes(x.id)} isLow={x.track === "layer"} move={(at, to) => edit({ do: "move_key", id: x.id, at, to })} />} mark={review?.marks.get(x.id)} locked={x.file.kind === "scene" && isLocked(p, sceneOf(p, x.file))} fold={k === "main" && width > 34 && inside.canOpen(x) ? { isOpen: inside.media?.id === x.media, change: () => inside.toggle(x) } : undefined}
                art={b > a && !x.text && !x.shape ? <ItemArt video={p.id} x={x} drawn={drawn.get(x.media)} sound={p.sound_code} zoom={zoom} height={HIGH[k]} from={a} to={b} /> : null} />
            })}
            {k === "main" && !held && !review && L.filter((x, i) => canCross(x) && !x.locked && !x.hidden && isSeen(x) && Math.min(x.length, L[i - 1]?.length ?? 0) * zoom >= CUT_ROOM).map((x) => <CutButton key={`cut ${x.id}`} x={x} left={LABEL + x.start * zoom} seek={(n) => { clock.a.pause(); seek(n) }} />)}
          </div>
        ))}
        <InsideRows inside={inside} L={L} top={top.main + MAIN + GAP} height={LAYER} gap={ROW - LAYER} label={LABEL} zoom={zoom} clock={clock} isHidden={!!held} seek={seek} />
        {!!words && <SaidRow head={partHead("voice")} isSilent={isSilent("voice")} p={p} said={said} top={top.main + MAIN + GAP + opened} height={says} label={LABEL} zoom={zoom} scroll={scroll} wide={wide} isHidden={!!held?.shift && !held.to} shift={(x: Spoken) => (held?.push && x.start >= from! ? held.push : 0)} canEdit={!review} go={(n) => { clock.a.pause(); seek(n) }} />}
        {clicks > 0 && <PageSounds head={partHead("effects")} isSilent={isSilent("effects")} p={p} hits={hits} top={top.hits} height={HITS} label={LABEL} zoom={zoom} scroll={scroll} wide={wide} isHidden={!!held?.shift && !held.to} go={(n) => { clock.a.pause(); seek(n) }} ask={ask && ((x: number, y: number, h: Effect) => { const e = p.sound_effects![h.i]!; ask(x, y, { a: e.t, b: e.until, at: h.start / FPS, text: $t`Sound "${serverText(e.about).split(",")[0]}": ` }) })} />}
        {held?.shift && !held.to ? <i className="heHole" style={{ left: LABEL + (L.find((x) => x.id === held.id)?.start ?? 0) * zoom, width: (L.find((x) => x.id === held.id)?.length ?? 0) * zoom - 1, top: top.main, height: MAIN }} /> : null}
        {(drop ?? held?.to) && target((drop ?? held?.to)!)}
        {line !== null && <i className="heSnap" style={{ left: LABEL + line * zoom }} />}
        {last > 0 && <div className="heHead" ref={head} role="slider" tabIndex={0} aria-label={$t`Playhead`} aria-valuemin={0} aria-valuemax={Math.max(0, total - 1)} onPointerDown={(e) => { e.stopPropagation(); scrub(e) }} />}
      </div>
    </div>
  </>)
}

/** What is on a row of layers, when it is all the same. */
const rowKind = (L: Placed[]) => (L.every((x) => x.text) ? "text" : L.every((x) => x.shape) ? "shape" : L.every((x) => x.file.kind === "image") ? "image" : L.every((x) => x.file.kind === "video") ? "video" : "")
const ROW_ICONS: Record<string, IconName> = { text: "text", shape: "object", image: "picture", video: "shortcut" }
const rowName = (L: Placed[]) => (L[0] && rowKind(L) ? kindOf(L[0]) : NAMES.layer)

/** Shows what is in a scene, or folds it away. */
interface Fold { isOpen: boolean; change: () => void }
const FoldButton = ({ isOpen, change, c }: Fold & { c: string }) => { const about = isOpen ? $t`Close this scene` : $t`Show what is in this scene`; return <button type="button" className={c} aria-expanded={isOpen} aria-label={about} data-tip={about} onPointerDown={(e) => e.stopPropagation()} onClick={change}><Icon n="chevron" /></button> }

/** Hides, silences and locks a whole row. */
function RowHead({ name, icon, L, canChange, style, fold }: { fold?: Fold; name: string; icon: IconName; L: Placed[]; canChange: boolean; style?: React.CSSProperties }) {
  const x = L[0], change = (d: { hidden?: boolean; silent?: boolean; locked?: boolean }) => x && void edit({ do: "row", track: x.track, ...(x.track === "layer" && { row: x.row }), ...d })
  const button = (on: boolean, n: IconName, about: string, f: () => void) => <button type="button" className="gh sq" aria-pressed={on} aria-label={`${name}: ${about}`} data-tip={about} disabled={!canChange} onPointerDown={(e) => e.stopPropagation()} onClick={f}><Icon n={n} /></button>
  return <span className="heName" style={style}><i data-tip={name}><Icon n={icon} /></i><span>{name}</span>{fold && <FoldButton {...fold} c="heFold" />}{x && <span className="heMarks">
    {(x.track === "main" || x.track === "layer" || x.track === "captions") && button(!!x.hidden, x.hidden ? "hidden" : "eye", x.hidden ? $t`Show this row` : $t`Hide this row`, () => change({ hidden: !x.hidden }))}
    {L.some((y) => y.file.sound) && button(!!x.silent, x.silent ? "mute" : "stream0", x.silent ? $t`Sound on` : $t`Mute this row`, () => change({ silent: !x.silent }))}
    {button(!!x.locked, x.locked ? "lock" : "unlock", x.locked ? $t`Unlock this row` : $t`Lock this row`, () => change({ locked: !x.locked }))}
  </span>}</span>
}

function Part({ x, video, style, on, held, trimming, late, press, click, art, mark, locked, points, fold }: { fold?: Fold; points?: React.ReactNode;
  /** the agent leaves it alone */ locked: boolean
  x: Placed; video: string; style: React.CSSProperties; on: boolean; held: boolean; trimming: boolean; /** how much of it comes after the last picture, 0 to 1 */ late: number
  press: (e: Press, x: Placed, kind: Drag["kind"]) => void; click: (e: Click, x: Placed) => void; art: React.ReactNode; mark?: ChangeKind
}) {
  const m = x.file, name = nameOf(m), scene = m.kind === "scene", still = x.length - moving(x), stillWide = (still / x.length) * Number(style.width)
  const lateName = x.text || x.track === "layer" ? $t`Not seen after the last picture` : $t`Not heard after the last picture`
  const about = [name, mark && MARKS[mark], kindOf(x), $t`starts at ${stamp(x.start)}`, $t`${((x.line ? x.end - x.start : x.length) / FPS).toFixed(1)} seconds long`, (x.speed ?? 1) !== 1 && $t`at ${speedName(x.speed!)} speed`, (locked || x.locked) && $t`locked`, x.hidden && $t`hidden`, m.copy === "running" && $t`being prepared, ${Math.round(m.progress * 100)}%`, m.copy === "failed" && (scene ? $t`No longer in the video` : m.problem || $t`Could not be read`), still > 0 && $t`the last picture is held for ${(still / FPS).toFixed(1)} seconds`, late > 0 && lateName].filter(Boolean).join(", ")
  return (
    <div className="heItem" data-video={video} data-id={x.id} data-kind={m.kind} data-on={on ? "" : undefined} data-held={held ? "" : undefined} data-copy={m.copy === "ready" ? undefined : m.copy} data-muted={x.muted || x.silent ? "" : undefined} data-hidden={x.hidden ? "" : undefined} data-locked={x.locked ? "" : undefined} data-mark={mark} style={style} title={late > 0 ? lateName : undefined}>
      <button type="button" aria-pressed={on} aria-label={about} onPointerDown={(e) => press(e, x, "move")} onClick={(e) => click(e, x)} onKeyDown={(e: KeyboardEvent) => { if (e.key === " ") e.preventDefault() }}>
        {art}
        <b>{x.shape && <Icon n={x.shape.figure} />}{locked && <Icon n="lock" />}{x.muted && <Icon n="mute" />}{(x.speed ?? 1) !== 1 && <small>{speedName(x.speed!)}</small>}{mark && <em>{MARKS[mark]}</em>}<span>{trimming ? stamp(x.length) : name}</span></b>
        {still > 0 && <i className="heStill" style={{ width: `${(still / x.length) * 100}%` }}>{stillWide > 44 && <span>{stillWide > 150 ? $t`Holds the last picture` : $t`Held`}</span>}</i>}
        {late > 0 && <i className="heLate" style={{ width: `${late * 100}%` }} />}
        {m.copy === "running" && <i className="heCopy" style={{ transform: `scaleX(${m.progress})` }} />}
      </button>
      {m.copy === "failed" && !scene && <button type="button" className="heAgain" onClick={() => void retry(m.id)}>{$t`Try again`}</button>}
      {fold && <FoldButton {...fold} c="heOpen" />}
      {points}
      <i className="heEdge" data-edge="start" onPointerDown={(e) => press(e, x, "start")} />
      <i className="heEdge" data-edge="end" onPointerDown={(e) => press(e, x, "end")} />
    </div>
  )
}

/** Puts a file where it was let go. */
export const dropFile = (c: Pick<Carried, "footage">, d: Drop) => use({ footage: c.footage, track: d.track }, d.track === "main" ? { index: d.index } : { start: d.start, row: d.row, new_row: d.isNew })
