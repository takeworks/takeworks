// Captions as the server places them. They belong to what is said in a file, so where they are seen follows from the cuts
import { pictureOf } from "./lettering"
import { noFile, type Item, type Placed, type Text, type Timeline } from "./timeline"
import type { Video } from "./types"

/** What is seen for some time: first picture, the one after the last, the words, and which of them has another colour. */
export type Step = [start: number, end: number, words: string, light: number | null]
/** A caption at a place where it is seen. One of a clip that is there twice is seen twice. */
export interface CaptionLine { id: string; start: number; end: number; /** the picture of its file that is shown first */ from: number; /** how fast that is played */ speed: number; /** how many of its words a cut took away before these */ first: number; text: string; shown: Step[] }
/** `files`: how many somebody speaks in. `missing`: those without captions. `listens`: something has to be heard for them. */
export interface Captioning { state: { running: boolean; step: string; file: string; problem: string }; files: number; missing: number; listens: boolean; can_listen: boolean }

export const captionItems = (t: Timeline | null | undefined) => t?.items.filter((x) => x.track === "captions") ?? []

/** Every caption with its place, in the order of the video. How it looks comes from `items`, which may be ahead of the server. */
export function captionParts(lines: CaptionLine[] | undefined, items: Item[] | undefined): CaptionPart[] {
  if (!lines?.length || !items) return []
  const own = new Map(items.filter((x) => x.track === "captions").map((x) => [x.id, x]))
  return lines.flatMap((line) => { const x = own.get(line.id); return x?.text ? [{ ...x, text: x.text, file: noFile({ ...x.text, words: line.text }), start: line.start, end: line.end, line }] : [] })
}
export interface CaptionPart extends Placed { text: Text; line: CaptionLine }

/** The place in the row of what is there at this picture, or -1. */
export function indexOf<T>(L: T[], picture: number, start: (x: T) => number, end: (x: T) => number): number {
  let a = 0, b = L.length
  while (a < b) { const m = (a + b) >> 1; if (start(L[m]!) <= picture) a = m + 1; else b = m }
  return a && picture < end(L[a - 1]!) ? a - 1 : -1
}
export const captionAt = (L: Placed[], picture: number) => indexOf(L, picture, (x) => x.start, (x) => x.end)

/** The address of the picture of a step, the very one the finished file gets. */
export const stepPicture = (p: Video, x: Pick<Item, "text" | "caption">, [, , words, light]: Step) =>
  `${pictureOf(p, { ...x.text!, words })}&caption${light !== null && x.caption?.light ? `=${light}-${x.caption.light.slice(1)}` : ""}`

export const wordsOf = (s: string) => s.split(/\s+/).filter(Boolean)
/** All words of a caption, when those that are seen here were typed anew. */
export function whole(x: CaptionPart, typed: string): string {
  const all = wordsOf(x.text.words), { first, text } = x.line, after = first + wordsOf(text).length
  return first || after < all.length ? [...all.slice(0, first), typed.trim(), ...all.slice(after)].filter(Boolean).join(" ") : typed.trim()
}
