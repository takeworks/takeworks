// Movement. The server says what every value is at each picture, this only goes straight between the points it sent
import type { Item, Placed } from "./timeline"

export type Property = "x" | "y" | "scale" | "rotation" | "opacity" | "volume"
export type Ease = "linear" | "smooth" | "in" | "out" | "hold"
export type Motion = "zoom_in" | "zoom_out" | "pan_left" | "pan_right" | "pop_in" | "fade_in" | "fade_out"
export type Values = Partial<Record<Property, number>>
/** `at` is counted in the file. Without pictures of its own: from the first one of the item. */
export interface Key { at: number; value: number; ease: Ease }
export type Keys = Partial<Record<Property, Key[]>>
/** Points of the values that change, counted like the keys. */
export type Path = Partial<Record<Property, [at: number, value: number][]>>
export type Paths = Record<string, Path>
export interface Pose { x: number; y: number; scale: number; rotation: number; opacity: number }

const STILL: Record<Property, number> = { x: 0.5, y: 0.5, scale: 1, rotation: 0, opacity: 1, volume: 1 }
const first = (x: Placed) => (x.file.frames ? x.from : 0)

function straight(points: [number, number][], at: number): number {
  let a = 0, b = points.length
  while (a < b) { const m = (a + b) >> 1; if (points[m]![0] <= at) a = m + 1; else b = m }
  const from = points[a - 1], to = points[a]
  if (!from || !to) return (from ?? to)![1]
  return from[1] + ((to[1] - from[1]) * (at - from[0])) / (to[0] - from[0])
}
/** A value at one of its pictures, counted from its first one. What the hand holds counts more than anything else. */
export function valueAt(x: Placed, property: Property, picture: number): number {
  const held = x.held?.[property], points = x.keys?.[property] && x.path?.[property]
  return held ?? (points?.length ? straight(points, first(x) + picture) : x[property] ?? STILL[property])
}
export const poseAt = (x: Placed, picture: number): Pose => ({ x: valueAt(x, "x", picture), y: valueAt(x, "y", picture), scale: valueAt(x, "scale", picture), rotation: valueAt(x, "rotation", picture), opacity: valueAt(x, "opacity", picture) })
export const isStill = (p: Pose) => p.x === 0.5 && p.y === 0.5 && isPlain(p)
export const isPlain = (p: Pose) => p.scale === 1 && p.rotation === 0 && p.opacity === 1
export const isMoving = (x: Item) => Object.keys(x.keys ?? {}).some((k) => k !== "volume")

/** The pictures of the video at which it has points, with how it goes on from there. A cut may hide some. */
export function pointsOf(x: Placed): { at: number; ease: Ease; of: Property[] }[] {
  const all = new Map<number, { at: number; ease: Ease; of: Property[] }>(), by = x.start - first(x)
  for (const [property, keys] of Object.entries(x.keys ?? {}) as [Property, Key[]][]) for (const k of keys) {
    const at = k.at + by, old = all.get(at)
    if (at < x.start || at >= x.end) continue
    if (old) old.of.push(property); else all.set(at, { at, ease: k.ease, of: [property] })
  }
  return [...all.values()].sort((a, b) => a.at - b.at)
}
export const withPaths = (L: Placed[], paths: Paths | undefined): Placed[] => (paths ? L.map((x) => (paths[x.id] ? { ...x, path: paths[x.id] } : x)) : L)
