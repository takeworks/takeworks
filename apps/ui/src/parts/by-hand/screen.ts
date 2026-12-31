// Shows the picture of the timeline that belongs to the sound being heard. Two films lie on top of each other: one is seen,
// the other already waits at the first picture of what comes next, so a cut never shows black and never waits for the disk.
import { hasLight } from "@/lib/preview"
import type { PlayClock } from "@/lib/playback-clock"
import { BLACK, BLUR, fileIn, fillPart, filterOf, LARGER, sizeOf, type Size } from "@/lib/look"
import { isStill, poseAt } from "@/lib/moves"
import { FPS, inFile, type Crossing, type Media, type Placed, type Side } from "@/lib/timeline"
import type { ManualEdit } from "@/lib/types"
import { Film } from "./film"
import { Twin } from "./twin"

/** The second on the page that belongs to a picture of a scene. After its last one it stands still. */
const pageTime = (x: Placed, picture: number) => ((x.file.first ?? 0) + Math.max(0, Math.min(picture, x.file.frames - 1)) + 0.02) / FPS

const clipFile = (video: string, m: Media) => `/p/${video}/web/clips/${m.clip}.${m.kind === "image" ? "jpg" : "mp4"}`
/** The copy, or the original while the copy is being made. */
export const source = (video: string, m: Media) => (m.copy === "ready" ? (m.kind === "video" && hasLight(video, m.clip) ? `/p/${video}/web/clips/${m.clip}-light.mp4` : clipFile(video, m)) : `/footage/${m.footage}/${m.kind === "image" ? "thumb" : "file"}`)

class Slot {
  /** the file it holds */ url = ""
  /** the item it is for */ item = ""
  isFilm = false
  readonly box = document.createElement("div")
  private readonly reel = new Film(() => this.changed())
  readonly film = this.reel.box
  readonly photo = document.createElement("img")
  /** what is moved, and in it the part of the file that is left */ readonly moved = document.createElement("div")
  private readonly cut = document.createElement("div")
  /** the same picture behind it, large and blurred */ private readonly blurred = document.createElement("canvas")
  constructor(private readonly changed: () => void) {
    this.photo.alt = ""
    this.cut.append(this.film, this.photo)
    this.moved.append(this.cut)
    this.box.append(this.blurred, this.moved)
    // an original this window cannot play shows its small picture until the copy is there
    this.film.addEventListener("error", () => { const m = /^\/footage\/([^/]+)\/file$/.exec(this.url); if (m) { this.isFilm = false; this.photo.src = `/footage/${m[1]}/thumb`; this.kind() } })
    this.photo.addEventListener("load", changed)
  }
  private kind() { this.film.hidden = !this.isFilm; this.photo.hidden = this.isFilm }
  load(video: string, x: Placed, picture: number) {
    const url = source(video, x.file)
    this.item = x.id
    if (url !== this.url) {
      this.url = url
      this.isFilm = x.file.kind === "video"
      this.kind()
      if (this.isFilm) { this.reel.load(url) } else { this.film.removeAttribute("src"); this.photo.src = url }
    }
    this.stand(x, picture)
  }
  /** Stands still at this picture, as they are played. Where the file has no more, at its first or last one. */
  stand(x: Placed, picture: number) { if (this.isFilm) this.reel.stand(Math.max(0, Math.min(inFile(x, picture), x.file.frames - 1))) }
  /** Runs with the sound, which is at this second, as it is played. */
  run(x: Placed, second: number) { const at = second * (x.speed ?? 1); if (at < 0 || at * FPS >= x.file.frames) this.stand(x, Math.floor(second * FPS)); else if (this.isFilm) this.reel.run(at, x.speed) }
  get isReady() { return this.isFilm ? this.reel.isReady : this.photo.complete && this.photo.naturalWidth > 0 }
  /** Cuts it, mirrors it and gives it its colours, as the finished file does. */
  dress(x: Placed, k: Size, isLaid: boolean) {
    const { cut, film, photo } = this, size = sizeOf(x, k), file = fileIn(x, size), w = size.w / k.w, h = size.h / k.h, percent = (n: number) => `${+(n * 100).toFixed(4)}%`, tone = filterOf(x.tone)
    Object.assign(cut.style, { left: percent((1 - w) / 2), top: percent((1 - h) / 2), width: percent(w), height: percent(h), borderRadius: roundOf(x, size), transform: x.mirror_x || x.mirror_y ? `scale(${x.mirror_x ? -1 : 1},${x.mirror_y ? -1 : 1})` : "" })
    for (const e of [film, photo]) Object.assign(e.style, file ? { left: percent(file.left), top: percent(file.top), width: percent(file.w), height: percent(file.h), objectFit: "fill", filter: tone } : { left: "", top: "", width: "", height: "", objectFit: x.fit === "fit" ? "contain" : "", filter: tone })
    this.blurred.hidden = !(isLaid && x.behind === "blur")
    if (this.blurred.hidden || !this.isReady) return
    const c = this.blurred, g = c.getContext("2d")!, wide = Math.round(k.w / 8), tall = Math.round(k.h / 8), from = fillPart(x, k), natural = this.isFilm ? { w: film.videoWidth, h: film.videoHeight } : { w: photo.naturalWidth, h: photo.naturalHeight }
    if (c.width !== wide || c.height !== tall) { c.width = wide; c.height = tall }
    g.setTransform(x.mirror_x ? -1 : 1, 0, 0, x.mirror_y ? -1 : 1, x.mirror_x ? wide : 0, x.mirror_y ? tall : 0)
    g.drawImage(this.isFilm ? film : photo, from.left * natural.w, from.top * natural.h, from.w * natural.w, from.h * natural.h, 0, 0, wide, tall)
    c.style.filter = `${tone} blur(${(Math.min(this.box.clientWidth, this.box.clientHeight) * BLUR).toFixed(2)}px)`
  }
  show(yes: boolean) { this.box.toggleAttribute("data-on", yes) }
  empty() { this.url = this.item = ""; this.reel.empty(); this.photo.removeAttribute("src") }
}

/** The picture of a photo that lies over the others, with its clear parts. */
export const layerPhoto = (video: string, m: Media) => (m.clear && m.copy === "ready" ? clipFile(video, m).replace(/jpg$/, "png") : source(video, m))
/** Corners for CSS: a part of half the shorter side. */
export const roundOf = (x: Placed, size: Size) => { const r = ((x.round ?? 0) * Math.min(size.w, size.h)) / 2; return r ? `${(r / size.w) * 100}% / ${(r / size.h) * 100}%` : "" }

/** What is moved with an item, and what is moved with its whole frame. */
interface Boxes { slot?: Slot; moved: HTMLElement; whole: HTMLElement }
/** For so many pictures the second page stays where it is, until the first one shows the same. */
const SETTLES = 5

export class Screen {
  private readonly slots: [Slot, Slot]
  private seen = 0
  private main: Placed[] = []
  private peek: { item: Placed; picture: number } | null = null
  private crossings: { c: Crossing; first: Placed; second: Placed }[] = []
  private twin: Twin | null = null
  private isCrossed = false
  constructor(private readonly video: string, /** the size of the video */ private readonly size: Size, private readonly clock: PlayClock, private readonly frame: HTMLElement, /** shows a second of the page. It lies under the films */ private readonly page: (t: number) => void, /** what the page lies in */ private readonly under: () => HTMLElement | null) {
    this.slots = [new Slot(() => this.draw()), new Slot(() => this.draw())]
    frame.prepend(...this.slots.map((s) => s.box))
  }
  set(main: Placed[], peek: { item: Placed; picture: number } | null, crossings: Crossing[], page?: { url: string; edits: ManualEdit[] }) {
    this.main = main; this.peek = peek
    // while the hand moves something, the cut is not where the server says
    this.crossings = crossings.flatMap((c) => { const i = main.findIndex((x) => x.id === c.id), first = main[i - 1], second = main[i]; return first?.id === c.after && second && second.start * 2 === c.start + c.end && ![first, second].some((x) => x.hidden || (x.file.kind === "scene" && x.file.copy === "failed")) ? [{ c, first, second }] : [] })
    const url = page && this.crossings.some((x) => this.isPages(x)) ? page.url : ""
    if (url !== (this.twin?.url ?? "")) { this.twin?.close(); this.twin = url ? new Twin(url, this.size, page!.edits, () => this.draw()) : null; if (this.twin) this.frame.append(this.twin.box) }
    if (page) this.twin?.edit(page.edits)
    this.draw()
  }
  private isPages({ first, second }: { first: Placed; second: Placed }) { return first.file.kind === "scene" && second.file.kind === "scene" }
  /** Called for every picture of the window while the sound runs, and after every change. */
  draw() {
    const { clock, main } = this, picture = Math.floor(clock.t * FPS + 0.001)
    if (this.peek) return this.put(this.peek.item, this.peek.picture, null)
    const i = main.findIndex((x) => picture < x.end), now = main[i < 0 ? main.length - 1 : i]
    if (!now) return this.slots.forEach((s) => s.show(false))
    const running = !!clock.current && !clock.drag, crossing = this.crossings.find(({ c }) => picture >= c.start && picture < c.end)
    if (crossing) return this.cross(crossing, picture, running)
    const last = running && this.crossings.find((x) => picture >= x.c.end && picture < x.c.end + SETTLES && this.isPages(x))
    if (last && this.twin?.isReady) { this.uncross(); this.turn(this.twin.box, null, 1); this.twin.at(this.second(last.second, clock.t)) } else { this.twin?.show(false); this.uncross() }
    const coming = this.crossings.find(({ c, second }) => second === main[i + 1] && c.start >= picture)
    if (coming && this.isPages(coming)) this.twin?.at(pageTime(coming.second, coming.c.start - coming.second.start + coming.second.from))
    this.early = coming ? coming.second.start - coming.c.start : 0
    this.put(now, Math.min(picture, now.end - 1) - now.start + now.from, i < 0 ? null : main[i + 1] ?? null, clock.current && !clock.drag ? clock.t - now.start / FPS + now.from / FPS : undefined)
  }
  /** How many pictures before its cut the next one is seen. */
  private early = 0
  private isLast(x: Placed, second: number) { return Math.min(second, ((x.file.first ?? 0) + x.file.frames - 0.1) / FPS) }
  /** The second of the page at this one of the video. */
  private second(x: Placed, t: number) { return Math.max(((x.file.first ?? 0) + 0.02) / FPS, this.isLast(x, ((x.file.first ?? 0) + x.from - x.start) / FPS + t)) }
  private turn(box: HTMLElement, side: Side | null, opacity = side?.opacity ?? 1) {
    // whole pixels, and the two overlap rather than leave a line between them
    const k = devicePixelRatio || 1, by = side ? (side.x - 0.5) * this.frame.clientWidth * k : 0, x = (by < 0 ? Math.ceil(by) : Math.floor(by)) / k
    box.style.transform = side && (x || side.scale !== 1) ? `translate(${x}px) scale(${side.scale})` : ""
    box.style.opacity = opacity === 1 ? "" : String(opacity)
  }
  /** Everything as it is without a transition. */
  private uncross() {
    if (!this.isCrossed) return
    this.isCrossed = false
    for (const box of [...this.slots.map((s) => s.box), this.under()?.parentElement, this.twin?.box]) if (box) { this.turn(box, null); box.style.zIndex = box.style.background = "" }
  }
  /** Both items around a cut, each with its whole frame where the server says it is. */
  private cross({ c, first, second }: { c: Crossing; first: Placed; second: Placed }, picture: number, running: boolean) {
    const n = picture - c.start, t = this.clock.t, under = this.under(), pages = this.isPages({ first, second }), L = [first, second]
    this.isCrossed = true
    // the page stays with the first scene until the end, because two pages never change places in the same moment. While nothing runs it shows the one that can be changed by hand
    const onPage = pages ? (running || picture < second.start ? first : second) : L.find((x) => x.file.kind === "scene")
    const boxes = L.map((x): Boxes | null => {
      const at = picture - x.start + x.from
      if (x === onPage) { this.page(running ? this.second(x, t) : pageTime(x, at)); return under && { moved: under, whole: under.parentElement! } }
      if (x.file.kind === "scene") { this.twin?.at(running ? this.second(x, t) : pageTime(x, at)); return this.twin?.isReady ? { moved: this.twin.moved, whole: this.twin.box } : null }
      const url = source(this.video, x.file), other = L.find((y) => y !== x)!
      let slot = this.slots.find((s) => s.item === x.id && s.url === url)
      if (!slot) { slot = this.slots.find((s) => s.item !== other.id) ?? this.slots[1]; slot.load(this.video, x, at) }
      if (running) slot.run(x, t + (x.from - x.start) / FPS); else slot.stand(x, at)
      return slot.isReady || slot.box.hasAttribute("data-on") ? { slot, moved: slot.moved, whole: slot.box } : null
    })
    for (const s of this.slots) { const isSeen = boxes.some((b) => b?.slot === s); s.show(isSeen); if (!isSeen) s.film.pause() }
    this.twin?.show(boxes.some((b) => b?.whole === this.twin!.box))
    // the page lies under everything, so what lies over it goes away instead of the page coming
    const isUnder = second === onPage, [a, b] = [c.ways[0][n]!, c.ways[1][n]!], isMixed = isUnder && a.opacity === 1 && b.opacity < 1
    L.forEach((x, i) => {
      const box = boxes[i], side = i ? b : a
      if (!box) return
      this.place(box.slot ?? null, x, Math.max(x.from, Math.min(picture - x.start + x.from, x.from + x.length - 1)), box)
      this.turn(box.whole, side, isMixed && boxes[0] ? (i ? 1 : 1 - b.opacity) : side.opacity)
      if (box.whole !== under?.parentElement) box.whole.style.zIndex = String(i)
    })
  }
  /** Moves what is seen to its place in the frame. What lies behind it is seen around it. */
  private place(slot: Slot | null, x: Placed, picture: number, boxes?: Boxes) {
    const p = poseAt(x, picture - x.from), still = isStill(p), isLaid = !still || !!x.round || (x.fit === "fit" && x.file.kind !== "scene"), whole = this.frame.parentElement!, box = boxes ? boxes.moved : slot ? slot.moved : this.under(), behind = x.behind && x.behind !== "blur" ? x.behind : BLACK
    whole.toggleAttribute("data-laid", isLaid || !!boxes)
    whole.style.setProperty("--behind", boxes ? BLACK : behind)
    if (boxes) boxes.whole.style.background = behind
    slot?.dress(x, this.size, isLaid)
    if (!box) return
    if (!slot) { box.style.clipPath = x.round ? `inset(0 round ${roundOf(x, this.size)})` : ""; box.style.filter = filterOf(x.tone) }
    box.style.transform = still ? "" : `translate(${(p.x - 0.5) * 100}%,${(p.y - 0.5) * 100}%) rotate(${p.rotation}deg) scale(${p.scale})`
    box.style.opacity = still ? "" : String(p.opacity)
  }
  private put(now: Placed, picture: number, next: Placed | null, running?: number) {
    let slot = this.slots[this.seen]!, other = this.slots[1 - this.seen]!
    this.frame.toggleAttribute("data-gone", now.file.kind === "scene" && now.file.copy === "failed")
    if (now.file.kind === "scene") {
      const last = (now.file.first ?? 0) + now.file.frames - 1
      this.page(running === undefined ? pageTime(now, picture) : Math.min((now.file.first ?? 0) / FPS + running, (last + 0.9) / FPS))
      for (const s of this.slots) { s.show(false); s.film.pause() }
      this.place(null, now, picture)
      if (next && next.file.kind !== "scene") { if (other.item !== next.id || other.url !== source(this.video, next.file)) other.load(this.video, next, next.from - this.early); else other.stand(next, next.from - this.early) }
      return
    }
    if (slot.item !== now.id || slot.url !== source(this.video, now.file)) {
      const goesOn = slot.url === source(this.video, now.file) && Math.abs(slot.film.currentTime - (inFile(now, picture) + 0.5) / FPS) < 0.1 * Math.max(1, now.speed ?? 1)
      if (goesOn) slot.load(this.video, now, picture) // a split: the same film simply runs on
      else {
        if (other.item !== now.id || other.url !== source(this.video, now.file)) other.load(this.video, now, picture)
        if (!other.isReady) { // what was there stays until the new picture is
          if (running === undefined) other.stand(now, picture); else slot.film.pause()
          return
        }
        this.seen = 1 - this.seen
        ;[slot, other] = [other, slot]
        slot.show(true); other.show(false)
        other.film.pause()
      }
    }
    slot.show(slot.isReady || slot.box.hasAttribute("data-on"))
    if (slot.box.hasAttribute("data-on")) other.show(false) // after a transition both were seen
    if (running === undefined) slot.stand(now, picture); else slot.run(now, running)
    this.place(slot, now, picture)
    if (!next) return
    if (next.file.kind === "scene") return this.page(pageTime(next, next.from - this.early)) // under the film it already waits
    if (other.item !== next.id || other.url !== source(this.video, next.file)) other.load(this.video, next, next.from - this.early)
    else other.stand(next, next.from - this.early)
  }
  close() { this.twin?.close(); this.slots.forEach((s) => { s.empty(); s.box.remove() }) }
}
