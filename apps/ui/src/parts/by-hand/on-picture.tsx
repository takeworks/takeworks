// The frame around what is selected, on the picture: a clip, a photo, a text or a whole scene. Its middle is pulled to move it,
// its corners change the size, the round handle under it turns it. One pull is one step to undo
import { useEffect, useImperativeHandle, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type Ref } from "react"
import { aspectOf } from "@/lib/aspect"
import { edit, editor, hold as holdValues, pick, put, sketch, useEditor } from "@/lib/editor"
import { clamp } from "@/lib/format"
import { isLine, roomOf, SIDES } from "@/lib/layers"
import { sizeOf } from "@/lib/look"
import { isStill, poseAt, type Pose, type Values } from "@/lib/moves"
import { usePicture } from "@/lib/lettering"
import { useTimeValue, type PlayClock } from "@/lib/playback-clock"
import { clicked, clickedSize, clickedTurn, halfOf, linesOf, reachable, SIZES, upright } from "@/lib/pull"
import { usePreview } from "@/lib/preview"
import { FPS, nameOf, type Look, type Placed } from "@/lib/timeline"
import type { Video } from "@/lib/types"
import { $t } from "@/lib/i18n"

/** Pixels of the window: within which it clicks onto a line, a hand may shake, handles stay away from the edge of what is seen, and the turning handle from the frame. */
const REACH = 7, MOVED = 4, INSIDE = 12, BELOW = 26
/** Letters of a text, in its own size. */
const SMALLEST = 16, LARGEST = 600
/** Milliseconds after which keys or two fingers are done. */
const REST = 450

/** `from` and `to`: the ends of a line. The others next to them: the sides of an object. */
export type Grip = "move" | "size" | "turn" | "side" | "from" | "to" | "left" | "right" | "top" | "bottom"
/** Which way a side of an object looks. */
const WAYS = { left: [-1, 0], right: [1, 0], top: [0, -1], bottom: [0, 1] } as const
export interface Grips { /** x, y: where the hand came down. `moved`: it is a pull already */ begin: (x: number, y: number, part: Placed, grip: Grip, moved?: boolean) => void }
interface Hold { grip: Grip; part: Placed; pose: Pose; /** the picture under the playhead */ at: number; /** held by keys or two fingers, which have no end of their own */ soft: boolean; x: number; y: number; cx: number; cy: number; moved: boolean; angle: number; turned: number; values: Values | null; look: Look | null }

/** Just as it came: in the middle, and it fills the frame. */
export const isUsual = (x: Placed) => !Object.keys(x.keys ?? {}).some((k) => k !== "volume" && k !== "opacity") && isStill({ ...poseAt(x, 0), opacity: 1 }) && (x.fit === "fill" || x.file.kind === "scene")
export const fillAgain = (L: Placed[]) => edit({ do: "set", ids: L.map((x) => x.id), x: 0.5, y: 0.5, scale: 1, rotation: 0, ...(L.every((x) => x.file.kind !== "scene") && { fit: "fill" as const }) })

export function OnPicture({ p, L, clock, ref }: { p: Video; /** what can be selected on the picture */ L: Placed[]; clock: PlayClock; ref: Ref<Grips> }) {
  const box = useRef<HTMLDivElement>(null), frame = useRef<HTMLDivElement>(null), hold = useRef<Hold | null>(null), rest = useRef(0), k = aspectOf(p)
  const [guide, setGuide] = useState<{ x: number | null; y: number | null }>({ x: null, y: null }), [room, setRoom] = useState({ w: 0, h: 0, l: 0, t: 0, r: 0, b: 0 })
  const sight = usePreview((s) => `${s.zoom} ${s.x} ${s.y}`)
  const picked = useEditor((s) => s.picked), typing = useEditor((s) => s.typing), isCropping = useEditor((s) => !!s.cropping), now = useTimeValue(clock, () => (clock.current ? -1 : Math.floor(clock.t * FPS + 0.001)))
  const x = picked.length === 1 && !isCropping ? L.find((y) => y.id === picked[0] && y.id !== typing && y.start <= now && now < y.end && y.file.copy !== "failed") : undefined
  const letters = usePicture(p, x?.text), pose = x && poseAt(x, now - x.start), unit = Math.min(k.w, k.h) / 1080, room_ = x?.shape && roomOf(x.shape), size = !x ? null : room_ ? { w: room_.w * unit, h: room_.h * unit } : x.text ? letters && { w: (letters.w * x.text.size) / letters.size, h: (letters.h * x.text.size) / letters.size } : sizeOf(x, k)
  const lines = linesOf(k, !!p.templates?.some((t) => t.slug === "safezone")), live = useRef({ x, size, lines, k }); live.current = { x, size, lines, k }

  useLayoutEffect(() => { // how much is seen around the picture
    const e = box.current!, view = e.parentElement!, f = () => { const a = e.getBoundingClientRect(), v = view.getBoundingClientRect(), under = Math.max(0, parseFloat(getComputedStyle(view).paddingBottom) - 8) /* the chat lies there */; setRoom({ w: a.width, h: a.height, l: v.left - a.left, t: v.top - a.top, r: v.right - a.left, b: v.bottom - under - a.top }) }
    f()
    const o = new ResizeObserver(f)
    o.observe(e); o.observe(view)
    return () => o.disconnect()
  }, [sight])

  const begin = (X: number, Y: number, part: Placed, grip: Grip, moved = false, soft = false) => {
    done(true)
    ;(document.activeElement as HTMLElement | null)?.blur()
    clock.a.pause()
    if (editor().picked.length !== 1 || editor().picked[0] !== part.id) pick([part.id])
    const r = box.current!.getBoundingClientRect(), at = clamp(Math.floor(clock.t * FPS + 0.001), part.start, part.end - 1), from = poseAt(part, at - part.start), cx = r.left + from.x * r.width, cy = r.top + from.y * r.height
    hold.current = { grip, part, pose: from, at, soft, x: X, y: Y, cx, cy, moved, angle: Math.atan2(Y - cy, X - cx), turned: 0, values: null, look: null }
    requestAnimationFrame(() => frame.current?.focus({ preventScroll: true })) // then the arrow keys move it
  }
  const take = (values: Values) => { const d = hold.current!; d.values = { ...d.values, ...values }; holdValues(values, [d.part.id]) }
  /** `by`: how many times as large as before. */
  const grow = (d: Hold, by: number, free: boolean) => {
    const t = d.part.text, { k, lines, size } = live.current
    if (t && !d.part.keys?.scale) { // the letters themselves, so they stay sharp. The lines stay the same, so the width grows along
      const letters = Math.round(clamp(t.size * by, SMALLEST, LARGEST))
      d.look = { size: letters, width: +clamp(t.width * (letters / t.size), 0.1, 1).toFixed(3) }
      return sketch(d.look, [d.part.id])
    }
    const o = d.part.shape
    if (o && !d.part.keys?.scale) { // its edge stays as thick as it is
      const n = clamp(by, SIDES[0] / Math.min(o.wide, isLine(o) ? o.wide : o.tall), SIDES[1] / Math.max(o.wide, o.tall))
      d.look = { wide: Math.round(o.wide * n), ...(!isLine(o) && { tall: Math.round(o.tall * n) }) }
      return sketch(d.look, [d.part.id])
    }
    const r = box.current!.getBoundingClientRect(), to = clamp(d.pose.scale * by, ...SIZES), s = free || !size ? { size: to, x: null, y: null } : clickedSize(to, d.pose, halfOf(size, d.pose.rotation, k), lines, { x: REACH / r.width, y: REACH / r.height })
    setGuide({ x: s.x, y: s.y })
    take({ scale: +clamp(s.size, ...SIZES).toFixed(4) })
  }
  const shift = (d: Hold, dx: number, dy: number, free: boolean) => {
    const r = box.current!.getBoundingClientRect(), { k, lines, size } = live.current, half = size ? halfOf({ w: size.w * d.pose.scale, h: size.h * d.pose.scale }, d.pose.rotation, k) : { x: 0, y: 0 }
    const way = (w: "x" | "y", by: number, side: number) => (free ? { at: d.pose[w] + by, line: null } : clicked(d.pose[w] + by, half[w], lines[w], REACH / side)), X = way("x", dx, r.width), Y = way("y", dy, r.height)
    setGuide({ x: X.line, y: Y.line })
    // its middle never leaves the frame, so that a hand can always reach it. Something larger goes until its edge is there
    const reach = (at: number, half: number) => +clamp(at, Math.min(0, 1 - half), Math.max(1, half)).toFixed(4)
    take({ x: reach(X.at, half.x), y: reach(Y.at, half.y) })
  }
  /** One end of a line or one side of an object goes with the hand, the other one stays. When it moves over time, its middle stays instead. */
  const stretch = (d: Hold, e: PointerEvent) => {
    const o = d.part.shape!, { k } = live.current, r = box.current!.getBoundingClientRect(), px = r.width / k.w, own = (Math.min(k.w, k.h) / 1080) * d.pose.scale * px, stays = !d.part.keys?.x && !d.part.keys?.y
    const put = (x: number, y: number) => ({ x: +clamp((x - r.left) / r.width, 0, 1).toFixed(4), y: +clamp((y - r.top) / r.height, 0, 1).toFixed(4) })
    if (d.grip === "from" || d.grip === "to") {
      const way = d.grip === "to" ? 1 : -1, a = (d.pose.rotation * Math.PI) / 180, half = (o.wide * own) / 2, fixed = { x: d.cx - way * half * Math.cos(a), y: d.cy - way * half * Math.sin(a) }, dx = (e.clientX - fixed.x) * way, dy = (e.clientY - fixed.y) * way
      const turn = upright(clickedTurn((Math.atan2(dy, dx) * 180) / Math.PI, e.metaKey || e.ctrlKey, e.shiftKey)), wide = clamp(Math.hypot(dx, dy) / own, ...SIDES), b = (turn * Math.PI) / 180
      d.look = { wide: Math.round(wide), rotation: turn, ...put(fixed.x + (way * wide * own * Math.cos(b)) / 2, fixed.y + (way * wide * own * Math.sin(b)) / 2) }
    } else {
      const [wx, wy] = WAYS[d.grip as keyof typeof WAYS], a = (d.pose.rotation * Math.PI) / 180, ux = wx * Math.cos(a) - wy * Math.sin(a), uy = wx * Math.sin(a) + wy * Math.cos(a), side = wx ? "wide" : "tall", was = o[side]
      const by = (e.clientX - d.x) * ux + (e.clientY - d.y) * uy, now = clamp(was + (by / own) * (stays ? 1 : 2), ...SIDES), grown = ((now - was) * own) / 2
      d.look = { [side]: Math.round(now), ...(stays && put(d.cx + ux * grown, d.cy + uy * grown)) }
    }
    sketch(d.look, [d.part.id])
  }
  const pull = (e: PointerEvent) => {
    const d = hold.current
    if (!d) return
    const dx = e.clientX - d.x, dy = e.clientY - d.y, free = e.metaKey || e.ctrlKey, r = box.current!.getBoundingClientRect()
    if (!d.moved && Math.hypot(dx, dy) <= MOVED) return
    d.moved = true
    if (d.grip === "move") shift(d, dx / r.width, dy / r.height, free)
    else if (d.grip === "size") grow(d, Math.hypot(e.clientX - d.cx, e.clientY - d.cy) / Math.max(8, Math.hypot(d.x - d.cx, d.y - d.cy)), free)
    else if (d.grip === "side") { d.look = { width: +clamp((Math.hypot(e.clientX - d.cx, e.clientY - d.cy) * 2) / r.width / d.pose.scale, 0.1, 1).toFixed(3) }; sketch(d.look, [d.part.id]) }
    else if (d.grip !== "turn") stretch(d, e)
    else { // it can be turned round and round
      const a = Math.atan2(e.clientY - d.cy, e.clientX - d.cx)
      d.turned += upright(((a - d.angle) * 180) / Math.PI)
      d.angle = a
      const to = clickedTurn(d.pose.rotation + d.turned, free, e.shiftKey)
      take({ rotation: d.part.keys?.rotation ? to : upright(to) })
    }
  }
  const done = (keep: boolean) => {
    const d = hold.current
    clearTimeout(rest.current)
    if (!d) return
    hold.current = null
    setGuide({ x: null, y: null })
    if (!d.values && !d.look) return
    if (!keep) return sketch(null)
    if (d.look) void edit({ do: "set", ids: [d.part.id], ...d.look }); else put([d.part], d.values!, d.at, clock)
  }
  /** Keys and two fingers are done when nothing more comes. */
  const soon = () => { clearTimeout(rest.current); rest.current = window.setTimeout(() => done(true), REST) }

  const hand = useRef({ pull, done, grow, begin, soon }); hand.current = { pull, done, grow, begin, soon }
  useImperativeHandle(ref, () => ({ begin: (...a) => hand.current.begin(...a) }), [])
  useEffect(() => { // the window follows the hand, also outside of the picture
    const a = new AbortController(), o = { signal: a.signal }, view = box.current!.parentElement!
    addEventListener("pointermove", (e) => { if (!hold.current?.soft) hand.current.pull(e) }, o)
    addEventListener("pointerup", () => { if (!hold.current?.soft) hand.current.done(true) }, o)
    addEventListener("pointercancel", () => hand.current.done(false), o)
    addEventListener("keydown", (e) => { if (e.key === "Escape" && hold.current?.moved) { e.stopPropagation(); e.preventDefault(); given = fingers; hand.current.done(false) } }, { ...o, capture: true })
    // two fingers: the Mac window tells how far apart they are, others turn it into a wheel with Ctrl
    let fingers = false, /** taken back with Escape while they are still down */ given = false, scale = 1
    const pinch = (to: number, free: boolean) => {
      const { x } = live.current
      if (!x) return
      if (!hold.current?.soft) hand.current.begin(0, 0, x, "size", true, true)
      scale = to
      hand.current.grow(hold.current!, to, free)
    }
    view.addEventListener("gesturestart", (e) => { if (!live.current.x) return; e.preventDefault(); hand.current.done(true); fingers = true; given = false }, o)
    view.addEventListener("gesturechange", (e) => { if (!fingers) return; e.preventDefault(); const g = e as Event & { scale: number; metaKey: boolean }; if (!given) pinch(g.scale, g.metaKey) }, o)
    view.addEventListener("gestureend", (e) => { if (!fingers) return; e.preventDefault(); fingers = false; hand.current.done(true) }, o)
    view.addEventListener("wheel", (e) => { if (!e.ctrlKey || fingers || !live.current.x) return; e.preventDefault(); pinch((hold.current?.soft ? scale : 1) * Math.exp(-e.deltaY / 100), e.metaKey); hand.current.soon() }, { ...o, passive: false })
    return () => { a.abort(); hand.current.done(true) }
  }, [])
  const arrow = (e: KeyboardEvent) => {
    const way = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key]
    if (!way || !x || e.metaKey || e.ctrlKey || e.altKey) return
    e.preventDefault(); e.stopPropagation()
    if (!hold.current?.soft) { begin(0, 0, x, "move", true, true) }
    const d = hold.current!, by = e.shiftKey ? 10 : 1, from = { x: d.values?.x ?? d.pose.x, y: d.values?.y ?? d.pose.y }
    take({ x: clamp(from.x + (way[0]! * by) / k.w, 0, 1), y: clamp(from.y + (way[1]! * by) / k.h, 0, 1) })
    soon()
  }

  const px = room.w / k.w, mid = pose && { x: pose.x * room.w, y: pose.y * room.h }, w = size && pose ? size.w * pose.scale * px : 0, h = size && pose ? size.h * pose.scale * px : 0
  const place = (dx: number, dy: number): CSSProperties => { // from the middle, in its own directions
    const a = (pose!.rotation * Math.PI) / 180, to = { x: mid!.x + dx * Math.cos(a) - dy * Math.sin(a), y: mid!.y + dx * Math.sin(a) + dy * Math.cos(a) }
    const at = reachable(mid!, to, { l: room.l + INSIDE, t: room.t + INSIDE, r: room.r - INSIDE, b: room.b - INSIDE })
    return { left: at.x, top: at.y }
  }
  const grip = (g: Grip) => (e: React.PointerEvent) => { if (e.button) return; e.preventDefault(); e.stopPropagation(); begin(e.clientX, e.clientY, x!, g) }
  /** A line that stands still is pulled by its ends, which turn it too. */
  const hasEnds = !!x?.shape && isLine(x.shape) && !(["x", "y", "rotation", "scale"] as const).some((o) => x.keys?.[o])
  /** The arrows of a corner that is turned. */
  const cursor = (dx: number, dy: number) => ["ew-resize", "nwse-resize", "ns-resize", "nesw-resize"][((Math.round((Math.atan2(dy, dx) * 180) / Math.PI / 45 + pose!.rotation / 45) % 4) + 4) % 4]
  return <div className="heGrips" ref={box}>
    {guide.x !== null && <i className="heMiddle" data-way="x" style={{ left: `${guide.x * 100}%` }} />}{guide.y !== null && <i className="heMiddle" data-way="y" style={{ top: `${guide.y * 100}%` }} />}
    {x && pose && mid && w > 0 && <>
      <div className="heSight" style={{ left: room.l, top: room.t, width: room.r - room.l, height: room.b - room.t }}>
        <div className="heGrip" data-line={hasEnds ? "" : undefined} ref={frame} tabIndex={0} role="group" aria-label={$t`${nameOf(x.file)} on the picture. Arrow keys move it`} onKeyDown={arrow} style={{ left: mid.x - room.l - w / 2, top: mid.y - room.t - h / 2, width: w, height: h, rotate: `${pose.rotation}deg` }} />
      </div>
      {hasEnds && (["from", "to"] as const).map((g) => <i key={g} data-grip="size" style={{ ...place(((g === "to" ? 1 : -1) * w) / 2, 0), cursor: "move" }} onPointerDown={grip(g)} />)}
      {x.shape && !isLine(x.shape) && (Object.keys(WAYS) as (keyof typeof WAYS)[]).filter((g) => (WAYS[g][0] ? h : w) > 36).map((g) => <i key={g} data-grip="side" style={{ ...place((WAYS[g][0] * w) / 2, (WAYS[g][1] * h) / 2), rotate: `${pose.rotation + (WAYS[g][0] ? 0 : 90)}deg`, cursor: cursor(WAYS[g][0], WAYS[g][1]) }} onPointerDown={grip(g)} />)}
      {!hasEnds && ([[-1, -1], [1, -1], [1, 1], [-1, 1]] as const).map(([a, b]) => <i key={`${a}${b}`} data-grip="size" style={{ ...place((a * w) / 2, (b * h) / 2), cursor: cursor(a, b) }} onPointerDown={grip("size")} />)}
      {x.text && [-1, 1].map((a) => <i key={a} data-grip="side" style={{ ...place(a * (w / 2 + (h < 48 ? 9 : 0)) /* clear of the corners */, 0), rotate: `${pose.rotation}deg`, cursor: cursor(a, 0) }} onPointerDown={grip("side")} />)}
      {!hasEnds && <i data-grip="turn" style={place(0, h / 2 + BELOW)} onPointerDown={grip("turn")} />}
    </>}
  </div>
}
