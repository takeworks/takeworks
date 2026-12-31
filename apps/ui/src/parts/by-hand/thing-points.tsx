// Points of a thing in a drawn scene: the diamond beside a value, and the row that goes from one to the next
import { Menu } from "@/components/ui/knowns/menu"
import { currentEdit, manual_edits, useEdits } from "@/lib/edits"
import type { Ease } from "@/lib/moves"
import { useTimeValue, type PlayClock } from "@/lib/playback-clock"
import { easePoints, isInScene, movedNow, movePoints, setPoint, stopped, thingPoints, withoutPoints } from "@/lib/thing-points"
import type { Thing } from "@/lib/things"
import { FPS, type Placed } from "@/lib/timeline"
import type { ManualEdit, Moved, PictureItem } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { SettingRow } from "../edit-panel"
import { Icon } from "../icon"
import { EASES } from "./movement"
import { Points } from "./points"

/** The timeline around a scene: where the playhead is, and the items one after the other. */
export interface OnTimeline { clock: PlayClock; main: Placed[]; seek: (picture: number) => void }

const itemHere = (main: Placed[], n: number) => main.find((x) => n >= x.start && n < x.end)
/** Is a scene under the playhead? The page waits under a clip, so it cannot tell. */
const useSceneHere = ({ clock, main }: OnTimeline) => useTimeValue(clock, () => itemHere(main, Math.floor(clock.t * FPS + 0.001))?.file.kind === "scene")

export function ThingPoint({ m, of, name, line }: { m: PictureItem; of: Moved[]; name: string; line: OnTimeline }) {
  const o = useEdits((s) => currentEdit(s.L, m)), isHere = useSceneHere(line) && isInScene(m), any = of.some((k) => o?.keys?.[k]?.length), on = isHere && of.some((k) => o?.keys?.[k]?.some((q) => q.at === m.at))
  const about = !isHere ? $t`Put the playhead on this part to set a point` : on ? $t`Remove the point here` : $t`Set a point here`
  const press = () => {
    line.clock.a.pause()
    if (on) return manual_edits(withoutPoints(o!, m.at!, of))
    let keys = o?.keys
    for (const k of of) keys = setPoint({ keys }, k, m.at!, movedNow(o, m, k))
    // what it was all the time is in the point now
    manual_edits({ keys, ...Object.fromEntries(of.map((k) => [k, undefined])) })
  }
  return <button type="button" className="hePoint" data-any={any ? "" : undefined} aria-pressed={on} aria-label={`${name}: ${about}`} data-tip={about} disabled={!isHere} onClick={(e) => { e.preventDefault(); press() }}><i /></button>
}

export function ThingPointRow({ m, line }: { m: PictureItem; line: OnTimeline }) {
  const o = useEdits((s) => currentEdit(s.L, m)), L = thingPoints(o), isHere = useSceneHere(line) && isInScene(m), at = m.at ?? 0, here = isHere ? L.find((k) => k.at === at) : undefined, before = L.findLast((k) => k.at < at), after = L.find((k) => k.at > at)
  if (!o || !L.length) return null
  // to the picture of the video that shows this one of the scene. A cut may have taken it away
  const place = (to: number) => { const n = Math.floor(line.clock.t * FPS + 0.001), x = itemHere(line.main, n), k = x && n + to - at; return x && k !== undefined && k >= x.start && k < x.end ? k : null }
  const step = (k: typeof before, name: string, c: string) => { const to = isHere && k ? place(k.at) : null; return <button type="button" className={`gh sq ${c}`} data-tip={name} aria-label={name} disabled={to === null} onClick={() => { line.clock.a.pause(); line.seek(to!) }}><Icon n="chevron" /></button> }
  return <SettingRow name={$t`Points`}>
    {step(before, $t`Previous point`, "hePrev")}{step(after, $t`Next point`, "heNext")}
    <button type="button" className="gh sq" data-tip={$t`No movement`} aria-label={$t`No movement`} onClick={() => manual_edits(stopped(o, m))}><Icon n="x" /></button>
    {here && after && <Menu aria-label={$t`How it goes on from here`} align="end" items={(Object.keys(EASES) as Ease[]).map((k) => ({ id: k, label: EASES[k], textValue: EASES[k], kind: "radio" as const, checked: here.ease === k }))} onSelect={(i) => manual_edits(easePoints(o, at, i.id as Ease))}
      trigger={<button type="button" className="bsp_" data-tip={$t`How it goes on from here`}><span>{EASES[here.ease]}</span><Icon n="textV" /></button>} />}
  </SettingRow>
}

/** On its bar in the timeline. `bar.first`: the picture of the page the bar begins with. */
export function BarPoints({ x, o, bar, label, zoom, clock }: { x: Thing; o: ManualEdit | undefined; bar: { start: number; end: number; first: number }; label: number; zoom: number; clock: PlayClock }) {
  const by = bar.start - bar.first + (x.since ?? 0), list = thingPoints(o).map((k) => ({ ...k, at: k.at + by })).filter((k) => k.at >= bar.start && k.at < bar.end)
  if (!o || !list.length) return null
  return <div className="heBarPoints" style={{ left: label + bar.start * zoom, width: (bar.end - bar.start) * zoom }}><Points x={bar} list={list} zoom={zoom} clock={clock} canMove isLow move={(at, to) => manual_edits(movePoints(o, at - by, to - by), "", x)} /></div>
}
