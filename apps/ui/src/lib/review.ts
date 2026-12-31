// What a change did to the timeline, to show it next to what was there before
import { captionItems } from "./captions"
import { $t } from "./i18n"
import { FPS, isStillLayer, nameOf, type Placed, type Timeline } from "./timeline"

export type ChangeKind = "added" | "removed" | "moved" | "trimmed" | "changed"
export interface Change { kind: ChangeKind; id: string; name: string }

/** The longest row of items that kept their order. The others are the ones that moved. */
function stayed(before: string[], now: string[]): Set<string> {
  const at = new Map(before.map((id, i) => [id, i])), row = now.filter((id) => at.has(id))
  const best = row.map(() => 1), from = row.map(() => -1)
  let end = -1
  row.forEach((id, i) => {
    for (let j = 0; j < i; j++) if (at.get(row[j]!)! < at.get(id)! && best[j]! + 1 > best[i]!) { best[i] = best[j]! + 1; from[i] = j }
    if (end < 0 || best[i]! > best[end]!) end = i
  })
  const out = new Set<string>()
  for (let i = end; i >= 0; i = from[i]!) out.add(row[i]!)
  return out
}

const look = (x: Placed) => JSON.stringify([x.text, x.shape, x.hidden, x.silent, x.crop, x.mirror_x, x.mirror_y, x.round, x.behind, x.tone, x.x, x.y, x.scale, x.rotation, x.opacity, x.keys])
/** What lies under a layer at the same time, of what is there on both sides. */
const lower = (L: Placed[], x: Placed, both: { has: (id: string) => boolean }) => (x.track !== "layer" ? "" : L.filter((y) => y.track === "layer" && y.row! < x.row! && both.has(y.id) && y.start < x.end && x.start < y.end).map((y) => y.id).sort().join())
/** Everything that is different, in the order of the video. One item can be there more than once. */
export function changes(before: Placed[], now: Placed[]): Change[] {
  const old = new Map(before.map((x) => [x.id, x])), there = new Set(now.map((x) => x.id)), out: Change[] = []
  const main = (L: Placed[]) => L.filter((x) => x.track === "main"), ids = (L: Placed[]) => main(L).map((x) => x.id)
  const still = stayed(ids(before), ids(now)), whole = (x: Placed) => x.from === 0 && x.length === x.file.frames
  /** How far the picture under a sound moved. A sound that only went along with it did not move. */
  const along = (x: Placed) => { const under = main(before).findLast((y) => y.start <= x.start), after = under && now.find((y) => y.id === under.id); return after ? after.start - after.from - (under.start - under.from) : 0 }
  for (const x of now) {
    const was = old.get(x.id), add = (kind: ChangeKind) => out.push({ kind, id: x.id, name: nameOf(x.file) })
    if (!was) { add("added"); continue }
    const by = x.start - x.from - (was.start - was.from)
    // one side of a text that was pulled leaves the other where it was
    const isPulled = isStillLayer(x) && x.end - was.end === along(was)
    if (x.track !== was.track || (x.track === "main" ? !still.has(x.id) : by !== 0 && by !== along(was) && !isPulled)) add("moved")
    // one that was whole and is whole again only became longer or shorter itself
    if ((x.from !== was.from || x.length !== was.length) && !(whole(x) && whole(was))) add("trimmed")
    if (x.volume !== was.volume || x.muted !== was.muted || !x.steps_back !== !was.steps_back || x.fit !== was.fit || x.fade_in !== was.fade_in || x.fade_out !== was.fade_out || JSON.stringify(x.sounds) !== JSON.stringify(was.sounds) || look(x) !== look(was) || lower(now, x, old) !== lower(before, was, there)) add("changed")
  }
  for (const x of before) if (!there.has(x.id)) out.push({ kind: "removed", id: x.id, name: nameOf(x.file) })
  return out
}

/** What happened to the captions. There are too many to name each of them. */
export function captionChange(before: Timeline, now: Timeline): Change | null {
  const a = captionItems(before), b = captionItems(now), old = new Map(a.map((x) => [x.id, JSON.stringify(x)])), there = new Set(b.map((x) => x.id))
  const other = b.find((x) => old.get(x.id) !== JSON.stringify(x)), gone = a.find((x) => !there.has(x.id)), first = other ?? gone
  return first ? { kind: !a.length ? "added" : !b.length ? "removed" : "changed", id: first.id, name: $t`captions` } : null
}

/** The second at which the other timeline shows what this one shows now. The same second when it is not there. */
export function sameMoment(t: number, from: Placed[], to: Placed[]): number {
  const picture = Math.floor(t * FPS + 0.001), x = from.find((y) => y.track === "main" && picture >= y.start && picture < y.end), y = x && to.find((z) => z.id === x.id)
  if (!x || !y) return t
  const at = y.start + Math.max(0, Math.min(y.length - 1, picture - x.start + x.from - y.from))
  return at === picture ? t : (at + 0.02) / FPS
}
