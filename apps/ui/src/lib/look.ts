// What is done to the picture of a clip itself: what is cut off, its corners, its colours, and what lies behind it.
// The finished file does the same with the same numbers: picture.rs in takeworks-timeline, dress.rs in takeworks-media
import type { Item, Placed } from "./timeline"

/** Parts of the whole picture, from 0 to 1. */
export interface Crop { left: number; top: number; right: number; bottom: number }
/** From -1 to 1, 0 is as it was. */
export interface Tone { light: number; contrast: number; saturation: number; warmth: number }
export interface Size { w: number; h: number }

export const UNCUT: Crop = { left: 0, top: 0, right: 0, bottom: 0 }
export const PLAIN: Tone = { light: 0, contrast: 0, saturation: 0, warmth: 0 }
export const BLACK = "#000000"
/** The least that is left of a side. */
export const LEAST = 0.05
/** How much larger than the frame the blurred picture behind is, and how far it is blurred, as a part of the shorter side. */
export const LARGER = 1.25, BLUR = 0.04

export const isCut = (x: Item) => !!x.crop && Object.values(x.crop).some((v) => v > 0)
export const isToned = (x: Item) => !!x.tone && Object.values(x.tone).some((v) => v !== 0)
export const sameTone = (a: Tone, b: Tone) => (Object.keys(PLAIN) as (keyof Tone)[]).every((k) => Math.abs(a[k] - b[k]) < 1e-6)

const BRIGHTNESS = [0.2126, 0.7152, 0.0722]
/** The new red, green and blue: how much of the old ones is in each, and what is added. The same formula as `Tone::matrix`. */
export function matrixOf(t: Tone): number[][] {
  const contrast = 1 + 0.4 * t.contrast, light = 2 ** (0.6 * t.light) * contrast, colour = 1 + t.saturation * (t.saturation > 0 ? 0.6 : 1), warmth = [1 + 0.15 * t.warmth, 1, 1 - 0.15 * t.warmth]
  return warmth.map((w, to) => [...BRIGHTNESS.map((b, from) => light * w * ((from === to ? colour : 0) + (1 - colour) * b)), 0.5 - 0.5 * contrast])
}

const SVG = "http://www.w3.org/2000/svg"
let shelf: SVGSVGElement | null = null
const filters = new Map<string, SVGFilterElement>()
/** These colours for CSS. The window draws again only when the name of a filter changes, so every colour has its own. */
export function filterOf(t: Tone | undefined): string {
  if (!t || sameTone(t, PLAIN)) return ""
  const values = matrixOf(t).map((row) => `${row.slice(0, 3).map((n) => n.toFixed(5)).join(" ")} 0 ${row[3]!.toFixed(5)}`).join(" ") + " 0 0 0 1 0"
  let f = filters.get(values)
  if (!f) {
    if (!shelf) { shelf = document.createElementNS(SVG, "svg"); shelf.setAttribute("aria-hidden", "true"); shelf.style.cssText = "position:absolute;width:0;height:0"; document.body.append(shelf) }
    f = document.createElementNS(SVG, "filter")
    f.id = `tone-${crypto.randomUUID().slice(0, 8)}`
    for (const [k, v] of Object.entries({ "color-interpolation-filters": "sRGB", x: "0", y: "0", width: "1", height: "1" })) f.setAttribute(k, v)
    const m = document.createElementNS(SVG, "feColorMatrix")
    m.setAttribute("type", "matrix"); m.setAttribute("values", values)
    f.append(m); shelf.append(f)
  } else filters.delete(values)
  filters.set(values, f) // the one used last is at the end
  if (filters.size > 80) { const [old, gone] = filters.entries().next().value!; gone.remove(); filters.delete(old) }
  return `url(#${f.id})`
}

const even = (side: number) => Math.max(2, Math.round(side / 2) * 2)
/** How large the picture of an item is in the frame before it is moved. */
export function sizeOf(x: Placed, k: Size): Size {
  if (x.fit !== "fit" || x.file.kind === "scene" || !x.file.w || !x.file.h) return { w: k.w, h: k.h }
  const c = x.crop ?? UNCUT, w = x.file.w * (1 - c.left - c.right), h = x.file.h * (1 - c.top - c.bottom), by = Math.min(k.w / w, k.h / h)
  return { w: Math.min(k.w, even(w * by)), h: Math.min(k.h, even(h * by)) }
}
/** Where all of the file lies, as parts of that picture. `null`: its size is not known yet. */
export function fileIn(x: Placed, size: Size): { left: number; top: number; w: number; h: number } | null {
  if (!x.file.w || !x.file.h || x.file.kind === "scene") return null
  const c = x.crop ?? UNCUT, wide = 1 - c.left - c.right, tall = 1 - c.top - c.bottom, by = Math.max(size.w / (x.file.w * wide), size.h / (x.file.h * tall)), w = (x.file.w * by) / size.w, h = (x.file.h * by) / size.h
  return { left: 0.5 - (c.left + wide / 2) * w, top: 0.5 - (c.top + tall / 2) * h, w, h }
}
/** The part of what is left that fills the frame, as parts of the whole file: left, top, width and height. */
export function fillPart(x: Placed, k: Size): { left: number; top: number; w: number; h: number } {
  const c = x.crop ?? UNCUT, wide = 1 - c.left - c.right, tall = 1 - c.top - c.bottom, shape = ((x.file.w || k.w) * wide) / ((x.file.h || k.h) * tall) / (k.w / k.h)
  const w = shape > 1 ? wide / shape : wide, h = shape < 1 ? tall * shape : tall
  return { left: c.left + (wide - w) / 2, top: c.top + (tall - h) / 2, w, h }
}
