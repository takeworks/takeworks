// Points of a thing in a scene an agent drew. They belong to the list of hand edits and are counted in pictures from the start of the scene.
// What a value is between them only the page says (crates/takeworks-page/src/assets/edits.js), and it sends it along with the selected thing
import type { Ease } from "./moves"
import type { ManualEdit, Moved, MovedKeys, PictureItem } from "./types"

export const USUAL: Record<Moved, number> = { x: 0, y: 0, s: 1, r: 0, o: 1 }
const MOVED = Object.keys(USUAL) as Moved[]
type Changed = Partial<ManualEdit>

/** Without empty lists, and nothing at all when there is no point left. */
const tidy = (keys: MovedKeys): MovedKeys | undefined => { const L = Object.entries(keys).filter(([, K]) => K.length); return L.length ? Object.fromEntries(L) : undefined }
const still = (of: Moved, value: number) => (value === USUAL[of] ? undefined : value)

/** Is the picture that is seen one of its scene? */
export const isInScene = (m: PictureItem) => m.at !== undefined && m.at >= 0 && m.at < (m.long ?? 0)
/** A value at the picture that is seen. A point that was just set counts before the page has answered. */
export function movedNow(o: Changed | undefined, m: PictureItem, of: Moved): number {
  const K = o?.keys?.[of]
  return K?.length ? (K.find((k) => k.at === m.at)?.value ?? m.pose?.[of] ?? K[0]!.value) : o?.[of] ?? USUAL[of]
}
export const setPoint = (o: Changed | undefined, of: Moved, at: number, value: number): MovedKeys => {
  const K = o?.keys?.[of] ?? []
  return { ...o?.keys, [of]: [...K.filter((k) => k.at !== at), { at, value, ease: K.findLast((k) => k.at <= at)?.ease ?? "smooth" }].sort((a, b) => a.at - b.at) }
}
/** What changes over time gets a point where the playhead is, everything else is the same all the time. */
export function withPoints(old: ManualEdit | undefined, m: PictureItem, d: Changed): Changed {
  const L = "keys" in d ? [] : MOVED.filter((k) => k in d && old?.keys?.[k]?.length)
  if (!L.length) return d
  const out = { ...d }; let keys = old!.keys
  for (const k of L) { keys = setPoint({ keys }, k, m.at!, d[k] ?? USUAL[k]); delete out[k] }
  return { ...out, keys }
}
/** Takes points away. The last one of a value leaves it as it was there. */
export function withoutPoints(o: ManualEdit, at: number, only: Moved[] = MOVED): Changed {
  const keys = { ...o.keys }, d: Changed = {}
  for (const k of only) { const K = keys[k], here = K?.find((q) => q.at === at); if (!K || !here) continue; keys[k] = K.filter((q) => q !== here); if (!keys[k].length) d[k] = still(k, here.value) }
  return { ...d, keys: tidy(keys) }
}
export const movePoints = (o: ManualEdit, at: number, to: number): Changed => ({ keys: Object.fromEntries(Object.entries(o.keys ?? {}).map(([k, K]) => { const here = K.find((q) => q.at === at); return [k, here ? [...K.filter((q) => q !== here && q.at !== to), { ...here, at: to }].sort((a, b) => a.at - b.at) : K] })) })
export const easePoints = (o: ManualEdit, at: number, ease: Ease): Changed => ({ keys: Object.fromEntries(Object.entries(o.keys ?? {}).map(([k, K]) => [k, K.map((q) => (q.at === at ? { ...q, ease } : q))])) })
/** No movement any more: it stays as it is at the picture that is seen. */
export const stopped = (o: ManualEdit, m: PictureItem): Changed => ({ ...Object.fromEntries((Object.keys(o.keys ?? {}) as Moved[]).map((k) => [k, still(k, Math.round(movedNow(o, m, k) * 1000) / 1000)])), keys: undefined })

export function thingPoints(o: Changed | undefined): { at: number; ease: Ease; of: Moved[] }[] {
  const all = new Map<number, { at: number; ease: Ease; of: Moved[] }>()
  for (const [of, K] of Object.entries(o?.keys ?? {}) as [Moved, NonNullable<MovedKeys[Moved]>][]) for (const k of K) { const old = all.get(k.at); if (old) old.of.push(of); else all.set(k.at, { at: k.at, ease: k.ease, of: [of] }) }
  return [...all.values()].sort((a, b) => a.at - b.at)
}
