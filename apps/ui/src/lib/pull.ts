// Where something on the picture goes while the hand pulls it. Only numbers: places and sizes are parts of the frame, from 0 to 1
import { clamp } from "./format"

/** What it clicks onto, across the frame and down. `middle`: for its own middle. `edges`: for its sides. */
export interface Lines { middle: number[]; edges: number[] }
/** The free part of a phone screen, as the server keeps it for captions, in `caption_place.rs`. */
export function linesOf(frame: { w: number; h: number }, safe: boolean): { x: Lines; y: Lines } {
  const tall = frame.h / frame.w, [side, top, bottom] = tall < 1 ? [0.13, 0.06, 0.066] : tall <= 1.6 ? [0.13, 0.07, 0.1] : [0.14, 0.13, 0.24]
  const of = (a: number, b: number): Lines => ({ middle: [0.5], edges: safe ? [0, 1, a, 1 - b] : [0, 1] })
  return { x: of(side!, side!), y: of(top!, bottom!) }
}

/** Half of the room it takes, across and down, also when it is turned. `w` and `h` are in pixels of the frame. */
export function halfOf(size: { w: number; h: number }, rotation: number, frame: { w: number; h: number }): { x: number; y: number } {
  const a = (rotation * Math.PI) / 180, c = Math.abs(Math.cos(a)), s = Math.abs(Math.sin(a))
  return { x: (size.w * c + size.h * s) / 2 / frame.w, y: (size.w * s + size.h * c) / 2 / frame.h }
}

/** The nearest place where it lies on a line, and that line. Its middle comes first. */
export function clicked(at: number, half: number, lines: Lines, reach: number): { at: number; line: number | null } {
  const near = (L: { at: number; line: number }[]) => L.filter((x) => Math.abs(x.at - at) < reach).sort((a, b) => Math.abs(a.at - at) - Math.abs(b.at - at))[0]
  return near(lines.middle.map((line) => ({ at: line, line }))) ?? near(lines.edges.flatMap((line) => [{ at: line - half, line }, { at: line + half, line }])) ?? { at, line: null }
}

/** The same for its size, which grows from its middle. `half`: at size 1. */
export function clickedSize(size: number, at: { x: number; y: number }, half: { x: number; y: number }, lines: { x: Lines; y: Lines }, reach: { x: number; y: number }): { size: number; x: number | null; y: number | null } {
  const all = (["x", "y"] as const).flatMap((way) => lines[way].edges.map((line) => { const to = Math.abs(line - at[way]) / half[way]; return { way, line, to, off: (Math.abs(to - size) * half[way]) / reach[way] } }))
  const best = all.filter((x) => x.off < 1 && x.to >= SIZES[0]).sort((a, b) => a.off - b.off)[0]
  return best ? { size: best.to, x: null, y: null, [best.way]: best.line } : { size, x: null, y: null }
}
export const SIZES = [0.1, 10] as const

/** Degrees a hand may be off so that it clicks onto a straight or a slanted one. */
const STRAIGHT = 4
/** `steps`: only every 15 degrees. */
export function clickedTurn(degrees: number, free: boolean, steps: boolean): number {
  if (steps) return Math.round(degrees / 15) * 15
  const near = Math.round(degrees / 45) * 45
  return !free && Math.abs(degrees - near) < STRAIGHT ? near : Math.round(degrees * 10) / 10
}
/** From -180 to 180. */
export const upright = (degrees: number) => degrees - 360 * Math.round(degrees / 360)

/** Where a handle can be reached: on its way from the middle, before that leaves what is seen. */
export function reachable(middle: { x: number; y: number }, to: { x: number; y: number }, room: { l: number; t: number; r: number; b: number }): { x: number; y: number } {
  const x = clamp(middle.x, room.l, room.r), y = clamp(middle.y, room.t, room.b), dx = to.x - x, dy = to.y - y
  const part = Math.min(1, dx > 0 ? (room.r - x) / dx : dx < 0 ? (room.l - x) / dx : 1, dy > 0 ? (room.b - y) / dy : dy < 0 ? (room.t - y) / dy : 1)
  return { x: x + dx * part, y: y + dy * part }
}
