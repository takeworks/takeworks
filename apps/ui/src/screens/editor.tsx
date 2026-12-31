// A video on its timeline. In Studio: the picture, what belongs to it, and the timeline under both. In Chat: the picture with its player
import { ReportButton } from "@/parts/problem-report"
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react"
import { createPortal, flushSync } from "react-dom"
import { SegmentedControl } from "@/components/ui/knowns/segmented-control"
import { addClips, stem, type Clip } from "@/lib/footage"
import { hasText, aspectOf } from "@/lib/aspect"
import { mmss, serverText } from "@/lib/format"
import { animate, C, N, setDigits, still } from "@/lib/motion"
import { captionParts } from "@/lib/captions"
import { addShape, addText, canSplit, duplicate, editor, indexAt, nudge, makeCaptions, order, pick, placedNow, redo, remove, leaveEditor, returnToEditor, setEditor, showTab, split, trimTo, undo, use, useEditor, type Carried, type Tab } from "@/lib/editor"
import { canLie } from "@/lib/layers"
import { withPaths } from "@/lib/moves"
import { useTime, useTimeValue } from "@/lib/playback-clock"
import { WINDOWS } from "@/lib/platform"
import { carry, go, modeGlide, notify, patch, read, shownView, useStore, view as show, work } from "@/lib/store"
import { closeTooltip } from "@/lib/tooltips"
import { captionChange, changes, sameMoment, type ChangeKind } from "@/lib/review"
import { drawnScenes, forgetOrder, lastDone, lastUndone, onTimeline, PageClock, sceneOf, stretch } from "@/lib/page"
import { deselect, readEdits, receiveEdits, redoEdit, undoEdit, useEdits } from "@/lib/edits"
import { Gap } from "@/parts/common"
import { EditPanel } from "@/parts/edit-panel"
import { useNote } from "@/parts/use-note"
import { PlayerBar } from "@/parts/player-bar"
import { FitButton, LightButton, StepButton, stepPicture, Volume, ZoomBox, ZoomButton } from "@/parts/preview-tools"
import { RangeBar } from "@/parts/range"
import { ResizeHandle } from "@/parts/resize-handle"
import { useReview } from "@/parts/review-bar"
import type { Note, Review } from "@/lib/types"
import { FPS, lengthOf, nameOf, placed, stamp } from "@/lib/timeline"
import { askWhenReady } from "@/lib/ask-when-ready"
import { hideChat } from "@/parts/floating-chat"
import { $t } from "@/lib/i18n"
import { AspectPicker } from "@/parts/aspect-picker"
import { AddButton } from "@/parts/footage"
import { CaptionPanel } from "@/parts/by-hand/captions"
import { WordsPanel } from "@/parts/by-hand/word-cut"
import { Changes } from "@/parts/by-hand/changes"
import { Files } from "@/parts/by-hand/files"
import { ItemMenu, type TimelineActions } from "@/parts/by-hand/item-menu"
import { LookPanel, mb } from "@/parts/by-hand/look"
import { ObjectButton } from "@/parts/by-hand/object-look"
import { useOutside } from "@/parts/by-hand/outside"
import { PartPanel } from "@/parts/by-hand/page-sound"
import { Player } from "@/parts/by-hand/player"
import { pointedAt } from "@/parts/by-hand/pointed"
import { isLocked, lockScene, Scenes } from "@/parts/by-hand/scenes"
import { useSound } from "@/parts/by-hand/sound"
import { Sounds } from "@/parts/by-hand/sounds"
import { Now } from "@/parts/by-hand/time-field"
import { dropFile, Tracks, type Sight, type TracksHandle } from "@/parts/by-hand/tracks"
import { useStretch } from "@/parts/by-hand/use-stretch"
import type { Placer } from "@/parts/by-hand/carry"
import { Icon, type IconName } from "@/parts/icon"
import { PlayButton } from "@/parts/timeline"
import { useMarks, type Frame } from "./marks"

const CMD = WINDOWS ? "Ctrl " : "⌘"
const carriedClip = (c: Clip): Carried => ({ footage: c.id, name: stem(c.name), kind: c.kind, length: c.kind === "image" ? 3 * FPS : Math.floor((c.seconds ?? 1) * FPS) })

/** isHeard: how loud the page is can be shown. isApart: it is known which of its sounds can be set. */
export function TimelineBody({ frame, isHeard, isApart }: { frame: Frame; isHeard: boolean; isApart: boolean }) {
  const { p, clock, root, slot, connected, floating } = frame, studio = frame.view === "studio", before = p.review?.arranged, isBefore = useStore((s) => s.before) && !!before, waits = !!p.review
  const shown = useMemo(() => (isBefore ? { ...p, timeline: before!.timeline, scenes: before!.scenes, captions: before!.captions, paths: before!.paths, crossings: before!.crossings } : p), [p, isBefore]), t = shown.timeline!, tracks = useRef<TracksHandle | null>(null)
  const tab = useEditor((s) => s.tab), picked = useEditor((s) => s.picked), soundPart = useEditor((s) => s.part), draft = useEditor((s) => s.draft), carried = useEditor((s) => s.carried)
  const L = useMemo(() => withPaths(placed(t, draft ?? t.items), shown.paths), [t, draft, shown.paths]), main = L.filter((x) => x.track === "main"), layers = L.filter((x) => x.track === "layer"), total = lengthOf(L)
  const captions = useMemo(() => captionParts(shown.captions, draft ?? t.items), [shown.captions, draft, t]), chosen = [...L, ...captions.filter((x, i) => captions.findIndex((y) => y.id === x.id) === i)].filter((x) => picked.includes(x.id))
  useEffect(() => { returnToEditor(p.id); return () => { leaveEditor(p.id); forgetOrder() } }, [])

  // ---- what an agent drew: its page is the picture of the scenes, and what is clicked on it can be changed there
  const drawn = !p.by_hand, [page] = useState(() => new PageClock(clock)), item = useEdits((s) => s.item)
  useLayoutEffect(() => { if (drawn) receiveEdits(p) }, [p])
  useLayoutEffect(() => { if (drawn) showTab("scenes") }, [])
  useEffect(() => { if (item) { setEditor({ part: null }); showTab("edit") } }, [item])
  useEffect(() => { if (soundPart) deselect() }, [soundPart])
  useEffect(() => { if (picked.length) deselect() }, [picked])
  const can = () => { const [u, r] = read().p?.timeline_undo ?? [0, 0], e = readEdits(), free = drawn && !read().p?.running; return { back: { timeline: u > 0, picture: free && e.undo.length > 0 }, again: { timeline: r > 0, picture: free && e.redo.length > 0 } } }
  const stepBack = (again = false) => { const k = again ? lastUndone(can().again) : lastDone(can().back); if (k === "picture") (again ? redoEdit : undoEdit)(); else if (k) void (again ? redo : undo)() }
  const hasPictureUndo = useEdits((s) => s.undo.length > 0) && drawn && !p.running, hasPictureRedo = useEdits((s) => s.redo.length > 0) && drawn && !p.running
  const gone = main.find((x) => x.file.kind === "scene" && x.file.copy === "failed")

  // ---- the agent, on the same timeline
  const chosenName = chosen.length === 1 ? nameOf(chosen[0]!.file) : ""
  const about = (): Note | null => { const [x, more] = chosen; if (!x || more) return null; return { a: drawn && x.file.kind === "scene" ? +(((x.file.first ?? 0) + x.from) / FPS).toFixed(2) : +(x.start / FPS).toFixed(2), at: +(x.start / FPS).toFixed(2), text: $t`“${nameOf(x.file)}” on the timeline`, item: `${x.id} in timeline.json` } }

  // ---- a change that waits for a yes: the timeline shows what it did, and holds still until then
  const sides = useMemo(() => (before ? { old: placed(before.timeline), now: placed(p.timeline!) } : null), [before, p.timeline]), changed = useMemo(() => { const c = before && captionChange(before.timeline, p.timeline!); return sides ? [...changes(sides.old, sides.now), ...(c ? [c] : [])] : [] }, [sides])
  /** The file of a scene from before the change. */
  const sceneFile = (review: Review, i: number) => { const first = Math.ceil((review.scenes[i]?.a ?? 0) * FPS - 0.001); return (before?.timeline ?? p.timeline)?.media.find((m) => m.kind === "scene" && m.copy === "ready" && (i ? m.first === first : !m.first))?.id }
  const marks = useMemo(() => {
    const redrawn = new Set(p.review?.changed.map((i) => sceneFile(p.review!, i))), all = [...(sides?.old ?? []), ...(sides?.now ?? [])]
    return new Map<string, ChangeKind>([...all.filter((x) => redrawn.has(x.media)).map((x) => [x.id, "changed"] as const), ...[...changed].reverse().map((c) => [c.id, c.kind] as const)])
  }, [changed, p.review])
  const toItem = (id: string, old: boolean) => { const x = (old ? sides?.old : sides?.now)?.find((y) => y.id === id) ?? (old ? before?.captions : p.captions)?.find((y) => y.id === id); if (!x) return; clock.a.pause(); flushSync(() => patch({ before: old })); seek(x.start) }
  const toScene = (review: Review, i: number) => {
    const file = sceneFile(review, i), y = file && L.find((z) => z.media === file)
    if (y) { clock.a.pause(); seek(y.start) } else notify($t`This scene is not on the timeline`)
  }
  const { bar, isShown: reviewing, em, number } = useReview(p, toScene, <Changes L={changed} to={toItem} />)
  const side = useRef(isBefore)
  useLayoutEffect(() => { // stays at the same moment of the video, wherever that is on the other side
    if (side.current === isBefore) return
    side.current = isBefore
    if (sides) { clock.D = total / FPS; clock.t = sameMoment(clock.t, isBefore ? sides.now : sides.old, isBefore ? sides.old : sides.now) }
  }, [isBefore])
  useEffect(() => { if (waits) { pick([]); deselect() } }, [waits])
  useEffect(() => { // hold B: what was there before
    const a = new AbortController(), o = { signal: a.signal }, up = () => { if (read().before) number(false) }
    addEventListener("keydown", (e) => { if (e.code === "KeyB" && !e.repeat && !e.metaKey && !e.ctrlKey && !e.altKey && !(e.target as Element).closest("input:not([type=range],[type=checkbox]),textarea,[contenteditable]")) number(true) }, o)
    addEventListener("keyup", (e) => { if (e.code === "KeyB") up() }, o)
    addEventListener("blur", up, o)
    return () => a.abort()
  }, [])
  useSound(clock, shown, isBefore)
  const at = () => Math.floor(clock.t * FPS + 0.001), seek = (n: number) => clock.mentions((Math.max(0, n) + 0.02) / FPS)
  const jump = (way: 1 | -1) => { const n = at(), x = way > 0 ? main.find((y) => y.start > n) : main.findLast((y) => y.start < n - (clock.current ? 18 : 0)); if (x) seek(x.start); else if (way < 0) seek(0) }
  useEffect(() => { const f = (e: Event) => { const n = onTimeline(placedNow(), (e as CustomEvent<number>).detail); if (n === null) notify($t`This moment was cut out of the video`); else { clock.a.pause(); seek(n) } }; addEventListener("seek-to", f); return () => removeEventListener("seek-to", f) }, [])

  // ---- what is said about a place in the picture, or about a stretch from A to B
  const ask = (x: number, y: number, n: Note) => {
    if (!connected) return notify($t`Connect an agent in Settings, then you can ask it to change this`)
    hideChat(false) // what is asked goes through the chat
    clock.a.pause(); writeNote(x, y, n)
  }
  /** What lies over the picture is named itself, at its time in the video. */
  const thing = (n: Note) => pointedAt(root.current!.querySelector(".heFrame"), n, aspectOf(p).w, [...layers, ...captions])
  const askPlace = (x: number, y: number, n: Note) => { const at = +clock.t.toFixed(2), own = thing(n); ask(x, y, { ...n, at, ...(own && { a: at, ...own }) }) }
  const askFilm = (x: number, y: number, n: Note) => { const own = thing(n); if (own) return ask(x, y, { ...n, at: n.a, ...own }); const i = main.find((z) => at() < z.end); ask(x, y, { ...n, at: n.a, ...(i ? { item: `${i.id} in timeline.json` } : {}) }) }
  const area = useStretch(p.id, clock, L, total, at, seek)
  const { asking, ask: writeNote, box: noteBox } = useNote(frame, (n) => { if (n.b) area.set(null) })
  const askArea = (x?: number, y?: number) => { if (!area.range) return; const r = root.current!.querySelector(".heArea")?.getBoundingClientRect(); ask(x ?? (r ? r.left + r.width / 2 - 142 : innerWidth / 2 - 142), y ?? (r ? r.top - 108 : innerHeight / 2), stretch(p, L, area.range.a, area.range.b)) }

  // ---- Chat: the player and its controls
  const [only, setOnly] = useState(false), [large, setLarge] = useState(false), digits = useRef<HTMLSpanElement>(null), notes = useStore((s) => s.notes.length), hadNotes = useRef(0), kh = aspectOf(p)
  useEffect(() => { if (hadNotes.current && !notes) setOnly(false); hadNotes.current = notes }, [notes])
  useEffect(() => { setOnly(false); setEditor({ typing: null, cropping: null }); if (studio) setLarge(false); area.once() }, [studio, waits]) // no tool goes on in the other view
  useEffect(() => { if (only && studio) { pick([]); deselect() } }, [only])
  useEffect(() => { if (only && studio && (picked.length || item || soundPart)) setOnly(false) }, [picked, item, soundPart]) // something new on the picture, or something selected: the hand takes it again
  useTime(clock, () => setDigits(digits.current, `${stamp(at())} / ${mmss(total / FPS)}`, 0))
  useEffect(() => { // the picture flies between Chat and Studio, and the sound goes on
    let flight: Animation | null = null
    modeGlide.measure = () => {
      closeTooltip()
      const picture = root.current!.querySelector<HTMLElement>(".heFrame")!, a = picture.getBoundingClientRect()
      flight?.cancel()
      return () => {
        const b = picture.getBoundingClientRect(), e = root.current!
        if (still() || !a.width || !b.width) return
        e.classList.add("floatingChat")
        flight = animate(picture, [{ transform: `translate(${a.left - b.left}px,${a.top - b.top}px) scale(${a.width / b.width})` }, { transform: "none" }], { duration: N.glide, easing: C.glide })
        if (flight) flight.onfinish = flight.oncancel = () => e.classList.remove("floatingChat")
        e.querySelectorAll(":scope>:is(.th,.hePanel,.heTime_),.tx_").forEach((x) => animate(x, [{ opacity: 0 }, { opacity: 1 }], { duration: N.slow }))
      }
    }
    return () => { modeGlide.measure = undefined }
  }, [])

  // Files added with + follow each other, for as long as the playhead stays where the last one put it
  const added = useRef<{ id: string; t: number } | null>(null)
  const add = async (c: Carried) => {
    if (c.kind === "audio") return void (await use({ footage: c.footage, track: c.track ?? "music" }, { start: at() }))
    const now = placedNow().filter((x) => x.track === "main"), after = added.current?.t === at() ? now.findIndex((x) => x.id === added.current!.id) + 1 : 0
    if (!(await use(c, { index: after || indexAt(now, at()) }))) return
    const x = placedNow().find((y) => y.id === editor().picked[0])
    if (x) { seek(x.start); added.current = { id: x.id, t: x.start } }
  }
  /** Let go on the picture: the first one is the video, the next ones lie over it. */
  const lay = async (c: Carried) => { if (canLie(c.kind) && placedNow().some((x) => x.track === "main")) await use({ footage: c.footage, track: "layer" }, { start: at() }); else await add(c) }
  const onPicture = (x: number, y: number) => { const r = root.current!.querySelector(".heFrame")!.getBoundingClientRect(); return x > r.left && x < r.right && y > r.top && y < r.bottom }
  const placer: Placer = { add: (c) => void add(c), drop: (c, x, y, free) => { if (onPicture(x, y)) return void lay(c); const d = tracks.current?.dropAt(c, x, y, free); if (d) void dropFile(c, d) } }
  const over = useOutside(`video:${p.id}`, studio, async (files, x, y) => {
    if (!files.length) return
    if (read().id !== p.id || !studio) return notify($t`Added to Footage of “${p.name}”`) // somebody went on while they were copied
    if (onPicture(x, y)) { if (!read().p?.review) for (const c of files.map(carriedClip)) await lay(c); return }
    let index: number | undefined
    for (const c of files.map(carriedClip)) {
      const d = tracks.current?.dropAt(c, x, y, false)
      if (!d) continue
      if (d.track === "main") index = index === undefined ? d.index : index! + 1
      void dropFile(c, { ...d, index })
    }
  })
  useMarks(frame, { cards: "installed", timeline: "", expanded: large ? "" : undefined, review: reviewing && studio ? "" : undefined, over: over ? "" : undefined })
  const begin = async (files: Clip[]) => { for (const c of files.map(carriedClip)) await use(c, c.kind === "audio" ? { start: 0 } : {}, p.id); if (read().id === p.id) pick([]) }

  useEffect(() => { const F = carry.files; carry.files = []; const { ask, song } = carry; carry.ask = null; carry.song = ""; if (F.length) void addClips(F, `video:${p.id}`).then(begin).then(() => !!song && use({ footage: `music:${song}`, track: "music" }, { start: 0 }, p.id)).then(() => ask && askWhenReady(p.id, ask)) }, []) // dropped on the first screen

  const keys = useRef<(e: KeyboardEvent) => void>(() => {})
  keys.current = (e) => {
    const T = e.target as Element, field = T.closest<HTMLInputElement>("input,textarea,[contenteditable]"), typing = !!field && !["range", "checkbox"].includes(field.type), cmd = e.metaKey || e.ctrlKey
    if (e.defaultPrevented || typing || document.querySelector("dialog[open]")) return
    if (!studio) {
      if (cmd || e.altKey) return
      const way = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0
      if (way && total && !field && !T.closest("[role=slider],[role=separator],[role=tab],[role=radio],[role=menu]")) { e.preventDefault(); return stepPicture(clock, way * (e.shiftKey ? FPS : 1)) }
      if (e.repeat) return
      if (e.key === " " && !T.closest("button,a,summary")) { e.preventDefault(); if (total) clock.play() }
      else if (e.code === "KeyC" && !waits) setOnly(!only); else if (e.code === "KeyF") setLarge(!large); else if (e.key === "Escape") { if (large) setLarge(false); else if (only) setOnly(false); else if (area.range) area.set(null); else { pick([]); deselect() } }
      return
    }
    const does = (f: () => unknown, again = false) => { e.preventDefault(); if (again || !e.repeat) void f() }
    const changing = (f: () => unknown, again = false) => does(waits ? () => notify($t`Keep or discard the edit first`) : f, again && !waits)
    if (cmd && !e.altKey) {
      if (e.code === "KeyZ") changing(() => stepBack(e.shiftKey), true)
      else if (e.code === "KeyY" && e.ctrlKey) changing(() => stepBack(true), true)
      else if (e.code === "KeyD") changing(duplicate)
      else if (e.code === "BracketRight") changing(() => order(e.shiftKey ? "front" : "forward"))
      else if (e.code === "BracketLeft") changing(() => order(e.shiftKey ? "back" : "backward"))
      else if (e.code === "KeyA") changing(() => pick(L.map((x) => x.id)))
      return
    }
    const way = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0
    if (way && !field) return e.altKey ? changing(() => nudge(way, e.shiftKey ? FPS : 1), true) : does(() => (clock.a.pause(), seek(at() + way * (e.shiftKey ? FPS : 1))), true)
    if (field || e.altKey) return
    if (e.key === " ") { if (!T.closest("button,a,summary") || T.closest(".heItem")) does(() => total && clock.play()) }
    else if (e.key === "Home") does(() => seek(0))
    else if (e.key === "End") does(() => seek(total - 1))
    else if (e.key === "Delete" || e.key === "Backspace") changing(remove)
    else if (e.code === "KeyC") does(() => connected && !waits && main.length && setOnly(!only))
    else if (e.key === "Escape") does(() => (only ? setOnly(false) : picked.length || soundPart ? pick([]) : area.set(null)))
    else if (e.key === "ArrowUp" || e.key === "ArrowDown") does(() => jump(e.key === "ArrowUp" ? -1 : 1), true)
    else if (e.code === "KeyI") does(area.from)
    else if (e.code === "KeyO") does(area.to)
    else if (e.code === "KeyK") { const x = chosen.length === 1 ? chosen[0] : main.find((y) => at() < y.end), scene = drawn && x ? sceneOf(p, x.file) : undefined; if (scene) does(() => lockScene(p, scene)) }
    else if (e.code === "KeyS") changing(() => split(at()))
    else if (e.code === "KeyT") changing(() => main.length && write())
    else if (e.code === "BracketLeft") changing(() => trimTo("start", at()))
    else if (e.code === "BracketRight") changing(() => trimTo("end", at()))
    else if (e.key === "-") does(() => tracks.current?.zoomBy(1 / 1.4), true)
    else if (e.key === "=" || e.key === "+") does(() => tracks.current?.zoomBy(1.4), true)
  }
  useEffect(() => { const f = (e: KeyboardEvent) => keys.current(e); addEventListener("keydown", f); return () => removeEventListener("keydown", f) }, [])

  const write = () => { clock.a.pause(); return addText(at(), total, $t`Your text`, "title") }
  const splits = useTimeValue(clock, () => canSplit([...L, ...captions], picked, at())), [undos, redos] = p.timeline_undo ?? [0, 0]
  const talk = p.captioning, canCaption = !!talk && (talk.files > 0 || captions.length > 0)
  const caption = () => { showTab("captions"); if (!captions.length && talk && !talk.state.running && talk.missing > 0 && (talk.can_listen || !talk.listens)) void makeCaptions() }
  const copying = t.media.filter((m) => m.copy === "running" && L.some((x) => x.media === m.id)), size = copying.reduce((n, m) => n + m.bytes, 0), part = size ? copying.reduce((n, m) => n + m.progress * m.bytes, 0) / size : 0
  const exporting = p.running && p.current === "export", job = p.steps.export.jobs.at(-1)?.[0] ?? "", done = /(\d+)%/.exec(job)?.[1]
  const tool = (icon: IconName, name: string, key: string, f: () => unknown, ok: boolean, c = "") => <button type="button" className={`gh sq ${c}`} data-tip={name} data-shortcut={key} aria-label={name} disabled={!ok} onClick={() => void f()}><Icon n={icon} /></button>
  frame.time.current = () => { const { item: i, box: b } = readEdits(); return { a: drawn ? +page.t.toFixed(2) : +clock.t.toFixed(2), at: +clock.t.toFixed(2), ...(i && b ? { x: Math.round(b.x + b.w / 2), y: Math.round(b.y + b.h / 2) } : {}) } }
  useEffect(() => { frame.setAbout(chosenName ? { name: chosenName, note: () => told.current(), clear: () => pick([]) } : undefined) }, [chosenName])
  useEffect(() => () => frame.setAbout(undefined), [])
  const told = useRef(about); told.current = about
  const pictures = useMemo(() => drawnScenes(shown, isBefore, isHeard), [shown.timeline, shown.scenes, p.version, p.sound_code, isBefore, isHeard])
  const sight = useRef<Sight>({ zoom: null, scroll: 0 }), slider = useRef<HTMLInputElement>(null), zoomable = total > 0
  const tabOf = (value: Tab, icon: IconName, name: string) => ({ value, label: "", icon: <Icon n={icon} />, title: name, ariaLabel: name })
  const tabs = [...(drawn ? [tabOf("scenes", "shortcut", $t`Scenes`)] : []), tabOf("footage", "open", "Footage"), tabOf("sounds", "music", $t`Sounds`), tabOf("words", "words", $t`Words`), ...(captions.length || talk?.state.running || tab === "captions" ? [tabOf("captions", "captions", $t`Captions`)] : []), tabOf("edit", "sliders", $t`Edit|by hand`)]
  const previous = drawn && !!p.undo && !waits
  const drawnOne = drawn && chosen.length === 1 ? sceneOf(p, chosen[0]!.file) : undefined
  const act: TimelineActions = {
    at, split: () => split(at()), canSplit: splits, write, caption: canCaption ? caption : undefined, fit: () => tracks.current?.fit(), selectAll: () => pick(L.map((x) => x.id)),
    undo: undos > 0 || hasPictureUndo ? () => stepBack() : undefined, redo: redos > 0 || hasPictureRedo ? () => stepBack(true) : undefined,
    lock: drawnOne && { on: isLocked(p, drawnOne), change: () => lockScene(p, drawnOne) },
  }
  const everything = [...L, ...captions]
  const onTracks = (e: Element) => (waits || !e.closest(".heTracks") ? undefined : (e.closest<HTMLElement>(".heItem")?.dataset.id ?? null))
  const onView = (e: Element) => (!studio || waits || !main.length ? undefined : (e.closest<HTMLElement>(".heWord")?.dataset.id ?? (e.closest(".heGrip") ? picked[0] : main.find((x) => at() < x.end)?.id)))
  return (
    <>
      {!studio && slot && createPortal(<Gap open={reviewing} c="dgf"><div className="dg">{bar}</div></Gap>, slot)}
      <section className={studio ? "heStage" : "center ps"} id="preview-panel" aria-label={$t`Preview`}>
        {!studio && <header className="dt"><b className="tn">Video</b><div className="r"><span className="strip">{hasText(p)}, {mmss(total / FPS)}</span>{previous && <button type="button" className="gh sm undo" disabled={p.running} data-tip={$t`Back to previous version`} aria-label={$t`Back to previous version`} onClick={() => void work("undo")}><Icon n="undo" />{$t`Previous`}</button>}<button type="button" className="sub sm" data-tip={$t`Switch view`} data-shortcut="Tab" onClick={() => show("studio")}><Icon n="shortcut" />{$t`Open Studio`}</button></div></header>}
        <ItemMenu key="picture" L={everything} act={act} under={onView}><ZoomBox className={studio ? "heBox" : "cvb"} of={`${p.id} ${studio} ${large}`}>
          <Player p={p} main={main} crossings={shown.crossings} layers={layers} captions={captions} canWrite={studio && !waits} clock={clock} only={only} ask={connected && !waits ? askFilm : undefined} asking={asking} page={drawn ? { clock: page, back: stepBack, ask: askPlace, canEdit: studio && !waits, em } : undefined} empty={<>
            <b>{$t`Start with your own clips`}</b><p>{$t`Drop clips, photos and sounds here, or pick them from your computer.`}</p>
            <AddButton scope={`video:${p.id}`} then={(files) => void begin(files)}>{$t`Add files`}</AddButton>
          </>} />
        </ZoomBox></ItemMenu>
        {studio && total > 0 && <div className="heCorner" role="toolbar" aria-label={$t`Preview`}><FitButton c="gh sq" /><ZoomButton c="gh" /><LightButton c="gh sq" /></div>}
        {studio ? <div className="heState" role="status">
          {exporting ? !(connected && floating) && <><span>{done ? $t`Exporting ${done}%` : $t`Exporting`}</span><i><i style={{ transform: `scaleX(${Number(done ?? 0) / 100})` }} /></i><button type="button" className="gh sm" onClick={() => void work("stop")}>{$t`Stop|job`}</button></>
            : p.error ? !(connected && floating) && <><span className="heBad">{serverText(p.error)}</span><ReportButton id={p.id} /></>
            : gone ? <span>{$t`“${nameOf(gone.file)}” is no longer in the video. Remove it from the timeline.`}</span>
            : copying.length > 0 && <><span>{$t`Preparing ${copying.length} file(s), about ${mb(size)}. You can already edit.`}</span><i><i style={{ transform: `scaleX(${part})` }} /></i></>}
        </div> : <PlayerBar D={total / FPS || 1} scenes={main.map((x) => ({ a: x.start / FPS, picture: pictures.get(x.media)?.picture ?? (x.file.footage ? `/footage/${x.file.footage}/thumb` : undefined) }))} dh={clock} tm={digits} only={only} setOnly={setOnly} volume={large} setLarge={setLarge} hidden={!total}
          passage={area.range && { a: area.range.a / FPS, b: area.range.b / FPS }} setRange={(r) => area.set(r && { a: Math.round(r.a * FPS), b: Math.round(r.b * FPS) })} ask={(x, y, n) => ask(x, y, stretch(p, L, Math.round(n.a * FPS), Math.round((n.b ?? n.a) * FPS)))} />}
      </section>
      {!studio && <ResizeHandle key="view" k="view" name={$t`Resize preview`} board="preview-panel" />}
      {studio && <>
        <aside className="hePanel" id="he-panel" aria-label={$t`Files and settings`}>
          <header><SegmentedControl size="sm" role="tablist" aria-label={$t`Right panel`} value={tab} onValueChange={(v) => showTab(v as Tab)} options={tabs} /></header>
          {tab === "scenes" ? <Scenes p={shown} main={main} drawn={pictures} clock={clock} marks={waits ? marks : undefined} go={(x) => { clock.a.pause(); seek(x.start) }} />
            : <div className="heBody" inert={waits}>{tab === "footage" ? <Files p={p} placer={placer} clock={clock} /> : tab === "sounds" ? <Sounds placer={placer} /> : tab === "words" ? <WordsPanel p={p} clock={clock} seek={(n) => { clock.a.pause(); seek(n) }} />: tab === "captions" ? <CaptionPanel p={p} clock={clock} seek={(n) => { clock.a.pause(); seek(n) }} /> : soundPart && !item && !chosen.length ? <PartPanel part={soundPart} L={L} /> : drawn && (item || !chosen.length) ? <EditPanel p={p} bare line={{ clock, main, seek }} /> : <LookPanel L={chosen} main={main} p={p} clock={clock} scene={chosen.length === 1 ? sceneOf(p, chosen[0]!.file) : undefined} picture={chosen[0] && pictures.get(chosen[0].media)?.picture} />}</div>}
          {!connected && <button type="button" className="heAgent" onClick={() => go("settings")}>{$t`Connect an agent`}</button>}
        </aside>
        <ResizeHandle k="tools" name={$t`Resize right panel`} board="he-panel" />
        <ItemMenu L={everything} act={act} under={onTracks}><section className="heTime_" aria-label={$t`Timeline`}>
          {reviewing && <div className="dg heReview" role="group" aria-label={$t`The agent's change`}>{bar}</div>}
          <header onMouseDown={(e) => { if (!(e.target as Element).closest("input")) e.preventDefault() }}>
            <div role="toolbar" aria-label={$t`Edit the timeline`}>
              {tool("undo", $t`Undo`, `${CMD}Z`, () => stepBack(), !waits && (undos > 0 || hasPictureUndo))}{tool("undo", $t`Redo`, WINDOWS ? "Ctrl Y" : "⇧⌘Z", () => stepBack(true), !waits && (redos > 0 || hasPictureRedo), "heFlip")}<i className="heBar" />
              {tool("text", $t`Write on the picture`, "T", write, !waits && main.length > 0)}
              <ObjectButton disabled={waits || !main.length} add={(look) => { clock.a.pause(); return addShape(at(), total, look) }} />
              <button type="button" className="gh sq" data-tip={$t`Write what is said on the picture`} aria-label={$t`Captions`} aria-pressed={tab === "captions"} disabled={waits || !canCaption} onClick={caption}><Icon n="captions" /></button>
              <button type="button" className="gh sq" data-tip={connected ? $t`Circle something on the picture and tell the agent what to change` : $t`Connect an agent in Settings, then you can ask it to change this`} data-shortcut="C" aria-label={$t`Circle something for the agent`} aria-pressed={only} disabled={!connected || waits || !main.length} onClick={() => setOnly(!only)}><Icon n="only" /></button>
              {tool("cut", $t`Split at the playhead`, "S", () => split(at()), splits && !waits)}{tool("copy", $t`Duplicate`, `${CMD}D`, duplicate, chosen.some((x) => !x.line))}{tool("trash", $t`Delete`, WINDOWS ? "Del" : "⌫", remove, chosen.length > 0)}<i className="heBar" />
              {tool("passage", $t`Select from A to B`, "I O", area.here, zoomable && !area.range)}
              {previous && <button type="button" className="gh sq" disabled={p.running} data-tip={$t`Back to the version before the agent's last change. Your cuts stay.`} aria-label={$t`Previous`} onClick={() => void work("undo")}><Icon n="history" /></button>}
            </div>
            <div className="hePlayer"><button type="button" className="gh sq heJump" data-tip={$t`Previous scene`} data-shortcut="↑" aria-label={$t`Previous scene`} disabled={!zoomable} onClick={() => jump(-1)}><svg viewBox="0 0 12 12" aria-hidden="true"><path d="M1 1h2v10H1zM11 1v10L4 6z" /></svg></button><StepButton clock={clock} by={-1} disabled={!zoomable} c="gh sq" /><PlayButton dh={clock} shortcut={$t`Space`} /><StepButton clock={clock} by={1} disabled={!zoomable} c="gh sq" /><button type="button" className="gh sq heJump" data-tip={$t`Next scene`} data-shortcut="↓" aria-label={$t`Next scene`} disabled={!zoomable} onClick={() => jump(1)}><svg viewBox="0 0 12 12" aria-hidden="true"><path d="M9 1h2v10H9zM1 1l7 5-7 5z" /></svg></button><Now clock={clock} total={total} seek={(n) => seek(Math.min(n, total - 1))} /><Volume c="gh sq" /></div>
            <div>
              {area.range ? <RangeBar d={{ a: area.range.a / FPS, b: area.range.b / FPS }} dh={clock} loop={area.looping} transcribe={area.play} edit={connected ? () => askArea() : undefined} discard={() => area.set(null)} /> : <>
                {!drawn && <><AspectPicker k={p.aspect ?? "9x16"} change={(k) => { if (k !== p.aspect) void work("aspect", { aspect: k }) }} /><i className="heBar" /></>}
                {tool("minus", $t`Zoom out`, "-", () => tracks.current?.zoomBy(1 / 1.4), zoomable)}
                <input type="range" className="heZoom" ref={slider} min={0} max={1000} defaultValue={0} disabled={!zoomable} aria-label={$t`Zoom of the timeline`} onChange={(e) => tracks.current?.zoomLevel(+e.currentTarget.value / 1000)} onPointerUp={(e) => e.currentTarget.blur()} />
                {tool("plus", $t`Zoom in`, "+", () => tracks.current?.zoomBy(1.4), zoomable)}
                <button type="button" className="gh sq" data-tip={$t`Show the whole video`} aria-label={$t`Show the whole video`} onClick={() => tracks.current?.fit()} disabled={!total}><Icon n="fit" /></button>
              </>}
            </div>
          </header>
          <Tracks isApart={isApart} p={shown} clock={clock} handle={tracks} review={waits ? { isBefore, marks } : undefined} drawn={pictures} sight={sight.current} slider={slider} area={{ range: area.range, set: area.set, ask: connected ? () => askArea() : undefined }} ask={connected ? ask : undefined} />
        </section></ItemMenu>
      </>}
      {noteBox}
      {carried && <div className="heGhost" style={{ transform: `translate(${carried.x + 12}px,${carried.y + 12}px)` }} aria-hidden="true">{carried.kind === "audio" ? <Icon n="music" /> : <img src={`/footage/${carried.footage}/thumb`} alt="" />}<b>{carried.name}</b></div>}
    </>
  )
}
