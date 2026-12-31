// What a note on the picture is about: the text, the object, the photo or the caption that was pointed at, not what lies under it
import { nameOf, type Placed } from "@/lib/timeline"
import type { Note } from "@/lib/types"

/** How much of a thing has to be inside of what was circled. */
const ENOUGH = 0.5

const inFrame = (frame: Element) => [...frame.querySelectorAll<HTMLElement>(".heWord[data-id]:not([data-soon])")]
/** The one on top there. */
function on(frame: Element, x: number, y: number) {
  for (const e of document.elementsFromPoint(x, y)) { const word = e.closest<HTMLElement>(".heWord[data-id]:not([data-soon])"); if (word && frame.contains(word)) return [word] }
  return []
}
function within(frame: Element, a: { l: number; t: number; r: number; b: number }) {
  return inFrame(frame).filter((e) => {
    const r = e.getBoundingClientRect(), w = Math.min(a.r, r.right) - Math.max(a.l, r.left), h = Math.min(a.b, r.bottom) - Math.max(a.t, r.top)
    return w > 0 && h > 0 && w * h >= ENOUGH * r.width * r.height
  })
}

/** `L`: what lies over the main row, with what is said. Nothing when the note is about the picture itself. */
export function pointedAt(frame: Element | null, n: Note, wide: number, L: Placed[]): Pick<Note, "item" | "name"> | null {
  if (!frame || n.x === undefined || n.y === undefined) return null
  const r = frame.getBoundingClientRect(), f = r.width / wide, x = r.left + n.x * f, y = r.top + n.y * f, w = ((n.w ?? 0) * f) / 2, h = ((n.h ?? 0) * f) / 2
  const circled = n.w ? within(frame, { l: x - w, t: y - h, r: x + w, b: y + h }) : [], ids = new Set((circled.length ? circled : on(frame, x, y)).map((e) => e.dataset.id)), found = L.filter((z, i) => ids.has(z.id) && L.findIndex((q) => q.id === z.id) === i)
  if (!found.length) return null
  const names = found.map((z) => nameOf(z.file).replace(/\s+/g, " ").trim())
  return { name: names.join(", "), item: `${found.map((z, i) => `“${names[i]}” (${z.id})`).join(" and ")} in timeline.json` }
}
