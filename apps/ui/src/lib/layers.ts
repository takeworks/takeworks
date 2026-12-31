// What lies over the main row: which row something goes to, and simple objects. The server has the last word, see rows.rs
import type { Item, Media, Placed } from "./timeline"
import { $t } from "./i18n"

export type Figure = "rectangle" | "circle" | "triangle" | "diamond" | "hexagon" | "star" | "bubble" | "line" | "arrow"
export type Dash = "solid" | "dashed" | "dotted"
/** An object. Sizes are pixels of a frame whose shorter side has 1080. An edge lies inside. A line only has an edge. */
export interface Shape { figure: Figure; fill?: string | null; /** a second color the inside goes over to */ fill_to?: string | null; /** the way to it in degrees: 0 is to the right, 90 is down */ fill_angle?: number; edge?: string | null; thick: number; dash?: Dash; /** the color of a soft shadow */ under?: string | null; wide: number; tall: number }
export const FIGURES: Record<Figure, string> = { rectangle: $t`Rectangle`, circle: $t`Circle`, triangle: $t`Triangle`, diamond: $t`Diamond`, hexagon: $t`Hexagon`, star: $t`Star`, bubble: $t`Speech bubble`, line: $t`Line`, arrow: $t`Arrow` }
/** The shortest and the longest side of an object. */
export const SIDES = [8, 4000] as const
/** How large a photo is when it is laid over the picture. */
export const OVER = 0.6

export const isLine = (s: Shape) => s.figure === "line" || s.figure === "arrow"
export const noFileFor = (s: Shape): Media => ({ id: "", kind: "shape", clip: "", footage: "", name: FIGURES[s.figure], frames: 0, sound: false, w: 0, h: 0, copy: "ready", progress: 0, bytes: 0 })
/** Can lie over the main row. */
export const canLie = (kind: string) => kind === "image" || kind === "video"

/** The same numbers as in object.rs. */
export const headOf = (s: Shape) => (s.figure === "arrow" ? Math.min(2.6 * s.thick + 14, s.wide) : 0)
export const WING = 0.62, NECK = 0.8
/** How much room it takes, in the same pixels. */
export const roomOf = (s: Shape) => ({ w: s.wide, h: isLine(s) ? 2 * Math.max(s.thick / 2, headOf(s) * WING) : s.tall })

/** Where something goes: on this row, or on a new one right above it. Row 1 is right above the main one, 0 is the main one itself. */
export interface Row { row: number; isNew: boolean }
export const topRow = (L: Pick<Item, "track" | "row">[]) => L.reduce((n, x) => (x.track === "layer" ? Math.max(n, x.row ?? 1) : n), 0)
/** Whether something fits there at that time. A row that is locked takes nothing. */
export const isFree = (L: Placed[], row: number, start: number, end: number, without = "") => !L.some((x) => x.track === "layer" && x.row === row && x.id !== without && (x.locked || (x.start < end && start < x.end)))
/** Pictures before a clip is seen that it starts to load, so that it is there in time. */
const EARLY = 60
export const isSoon = (x: Placed, picture: number) => x.file.kind === "video" && !x.hidden && picture < x.start && picture >= x.start - EARLY
/** What lies on top of what at this picture, the one on top last. */
export const layersAt = (L: Placed[], picture: number) => L.filter((x) => x.track === "layer" && !x.hidden && x.start <= picture && picture < x.end)
