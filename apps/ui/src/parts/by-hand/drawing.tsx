// An object as the window draws it. The finished file has the same shapes with the same numbers, see crates/takeworks-text/src/object.rs
import { useId } from "react"
import { headOf, isLine, NECK, WING, type Figure, type Shape } from "@/lib/layers"

/** The least a hand can hit of a line, in pixels of a frame whose shorter side has 1080. */
const HIT = 44
/** An edge takes at most this part of the shorter half side of something with corners. */
const DEEPEST = 0.3
/** Strokes and the gaps between them, as parts of the thickness. */
const DASHES = { dashed: [2.5, 1.5], dotted: [0.01, 1.9] } as const
type Point = readonly [number, number]
/** The corners of what has some, for half sides of 1. */
const CORNERS: Partial<Record<Figure, readonly Point[]>> = {
  triangle: [[0, -1], [1, 1], [-1, 1]],
  diamond: [[0, -1], [1, 0], [0, 1], [-1, 0]],
  hexagon: [[-0.5, -1], [0.5, -1], [1, 0], [0.5, 1], [-0.5, 1], [-1, 0]],
  star: [[0, -1], [0.278, -0.297], [1, -0.236], [0.45, 0.259], [0.618, 1], [0, 0.603], [-0.618, 1], [-0.45, 0.259], [-1, -0.236], [-0.278, -0.297]],
  bubble: [[-1, -1], [1, -1], [1, 0.62], [-0.2, 0.62], [-0.62, 1], [-0.56, 0.62], [-1, 0.62]],
}
/** Can its corners be round? */
export const hasCorners = (s: Shape) => s.figure === "rectangle" || !!CORNERS[s.figure]

const toward = (a: Point, b: Point): Point => { const long = Math.max(1e-9, Math.hypot(b[0] - a[0], b[1] - a[1])); return [(b[0] - a[0]) / long, (b[1] - a[1]) / long] }
/** Something with corners, every side of it moved inwards by `less`. */
function outlineOf(corners: readonly Point[], x: number, y: number, less: number, round: number): string {
  const n = corners.length, near = (L: Point[], i: number) => L[(i + n) % n]!, all: Point[] = corners.map(([a, b]) => [a * x, b * y])
  // where the two sides at a corner meet after both were moved
  const at = all.map((p, i): Point => {
    const into = toward(near(all, i - 1), p), on = toward(p, near(all, i + 1)), turn = into[0] * on[1] - into[1] * on[0]
    return less <= 0 || Math.abs(turn) < 1e-4 ? p : [p[0] + ((on[0] - into[0]) * less) / turn, p[1] + ((on[1] - into[1]) * less) / turn]
  })
  return at.map((p, i) => {
    const a = near(at, i - 1), b = near(at, i + 1), cut = (round * Math.min(Math.hypot(p[0] - a[0], p[1] - a[1]), Math.hypot(p[0] - b[0], p[1] - b[1]))) / 2, from = toward(p, a), to = toward(p, b)
    return `${i ? "L" : "M"}${p[0] + from[0] * cut} ${p[1] + from[1] * cut}` + (cut > 0 ? `Q${p[0]} ${p[1]} ${p[0] + to[0] * cut} ${p[1] + to[1] * cut}` : "")
  }).join("") + "Z"
}

/** The shadow is the one of letters of this size, see shadow.rs. */
const SHADOW = 240
function Shade({ id, color, unit, x, y }: { id: string; color: string; unit: number; x: number; y: number }) {
  const size = SHADOW * unit, radius = Math.max(1, Math.round(0.06 * size)), below = Math.round(0.05 * size), room = below + 3 * radius
  // three boxes of that half width are as soft as this
  const soft = Math.sqrt(((2 * radius + 1) ** 2 - 1) / 4)
  return <filter id={id} filterUnits="userSpaceOnUse" x={-x - room} y={-y - room} width={2 * (x + room)} height={2 * (y + room)} colorInterpolationFilters="sRGB"><feDropShadow dx="0" dy={below} stdDeviation={soft} floodColor={color} floodOpacity="0.7" /></filter>
}

/** An object around its middle. `unit`: pixels for each of its own. */
export function Drawing({ s, round, unit }: { s: Shape; round: number; unit: number }) {
  const id = useId().replace(/[^\w-]/g, ""), x = (s.wide * unit) / 2, y = (s.tall * unit) / 2, edge = s.edge ?? undefined, shade = s.under ? `url(#${id}s)` : undefined
  const dashes = (thick: number) => (s.dash && s.dash !== "solid" ? { strokeDasharray: DASHES[s.dash].map((n) => n * thick).join(" "), strokeLinecap: s.dash === "dotted" ? ("round" as const) : ("butt" as const) } : {})
  if (isLine(s)) {
    const thick = s.thick * unit, head = headOf(s) * unit, from = -x + thick / 2, to = head ? x - head * NECK : x - thick / 2
    return <>
      {s.under && <Shade id={`${id}s`} color={s.under} unit={unit} x={x} y={Math.max(thick / 2, head * WING)} />}
      <path className="heHit" d={`M${-x} 0H${x}`} strokeWidth={Math.max(HIT * unit, thick)} />
      <g filter={shade}>
        <path d={`M${Math.min(from, to)} 0H${to}`} stroke={edge} strokeWidth={thick} strokeLinecap={head ? "butt" : "round"} {...dashes(thick)} />
        {head > 0 && <path d={`M${x} 0L${x - head} ${-head * WING}V${head * WING}Z`} fill={edge} />}
      </g>
    </>
  }
  const corners = CORNERS[s.figure], thick = Math.min(s.thick * unit, x, y, corners ? Math.min(x, y) * DEEPEST : Infinity), radius = round * Math.min(x, y)
  const outline = (less: number, look: { fill?: string; stroke?: string; strokeWidth?: number; className?: string; strokeDasharray?: string }) => {
    if (corners) return <path d={outlineOf(corners, x, y, less, round)} {...look} />
    const a = Math.max(0, x - less), b = Math.max(0, y - less), r = Math.max(0, radius - less)
    return s.figure === "circle" ? <ellipse rx={a} ry={b} {...look} /> : <rect x={-a} y={-b} width={2 * a} height={2 * b} rx={r} ry={r} {...look} />
  }
  // where the edge is not closed, or its corners are drawn anew, the inside ends in the middle of it
  const less = edge && (corners || (s.dash ?? "solid") !== "solid") ? thick / 2 : 0
  const turn = ((s.fill_angle ?? 0) * Math.PI) / 180, right = Math.cos(turn), down = Math.sin(turn), far = Math.abs(x * right) + Math.abs(y * down)
  return <>
    {s.under && <Shade id={`${id}s`} color={s.under} unit={unit} x={x} y={y} />}
    {s.fill && s.fill_to && <linearGradient id={`${id}g`} gradientUnits="userSpaceOnUse" x1={-right * far} y1={-down * far} x2={right * far} y2={down * far}><stop offset="0" stopColor={s.fill} /><stop offset="1" stopColor={s.fill_to} /></linearGradient>}
    {!s.fill && outline(thick / 2, { className: "heHit", strokeWidth: Math.max(HIT * unit, thick) })}
    <g filter={shade}>
      {s.fill && outline(less, { fill: s.fill_to ? `url(#${id}g)` : s.fill })}
      {edge && outline(thick / 2, { fill: "none", stroke: edge, strokeWidth: thick, ...dashes(thick) })}
    </g>
  </>
}
