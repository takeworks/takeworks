// How something moves: movements that are ready with one click, and points of one's own
import type { ReactNode } from "react"
import { Menu } from "@/components/ui/knowns/menu"
import { aspectOf } from "@/lib/aspect"
import { edit, hold, put, sketch } from "@/lib/editor"
import { clamp } from "@/lib/format"
import { OVER } from "@/lib/layers"
import { isMoving, isPlain, isStill, pointsOf, poseAt, valueAt, type Ease, type Motion, type Property } from "@/lib/moves"
import { useTimeValue, type PlayClock } from "@/lib/playback-clock"
import { FPS, type Placed } from "@/lib/timeline"
import type { Video } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { Icon, type IconName } from "../icon"
import { canFollow, FollowClicks } from "./follow-clicks"
import { Group } from "./group"
import { Slider } from "./look"
import { NumberField } from "./number-field"
import { fillAgain, isUsual } from "./on-picture"
import { Row } from "./text-look"

export const MOTIONS: [Motion, IconName, string][] = [["zoom_in", "zoomIn", $t`Slowly closer`], ["zoom_out", "zoomOut", $t`Slowly further away`], ["pan_left", "panLeft", $t`Look slowly to the left`], ["pan_right", "panRight", $t`Look slowly to the right`], ["pop_in", "popIn", $t`Pop in`], ["fade_in", "fadeIn", $t`Appear`], ["fade_out", "fadeOut", $t`Disappear`]]
export const EASES: Record<Ease, string> = { smooth: $t`Smoothly`, linear: $t`Evenly`, in: $t`Starts slowly`, out: $t`Ends slowly`, hold: $t`Jumps` }

const pictureOf = (clock: PlayClock) => Math.floor(clock.t * FPS + 0.001)
/** The picture under the playhead, or the nearest one that this item has. */
const within = (x: Placed, n: number) => clamp(n, x.start, x.end - 1)

/** Sets or takes away a point for these values where the playhead is. */
export function PointButton({ x, of, name, clock }: { x: Placed; of: Property[]; name: string; clock: PlayClock }) {
  const now = useTimeValue(clock, () => pictureOf(clock)), isThere = now >= x.start && now < x.end, all = pointsOf(x).filter((k) => k.of.some((o) => of.includes(o))), on = all.some((k) => k.at === now)
  const about = !isThere ? $t`Put the playhead on this part to set a point` : on ? $t`Remove the point here` : $t`Set a point here`
  const press = () => {
    clock.a.pause()
    void edit(...(on ? of.filter((o) => x.keys?.[o]).map((property) => ({ do: "delete_key" as const, id: x.id, at: now, property })) : [{ do: "key" as const, id: x.id, at: now, ...Object.fromEntries(of.map((o) => [o, valueAt(x, o, now - x.start)])) }]))
  }
  return <button type="button" className="hePoint" data-any={all.length ? "" : undefined} aria-pressed={on} aria-label={`${name}: ${about}`} data-tip={about} disabled={!isThere} onClick={(e) => { e.preventDefault(); press() }}><i /></button>
}

/** A slider for a value that can change over time. */
export function ValueSlider({ L, of, name, clock, by, zero = 0, ...rest }: { L: Placed[]; of: Property; name: string; clock: PlayClock; /** what 1 is on the slider */ by: number; /** the value that is 0 there */ zero?: number; min: number; max: number; step: number; text: (v: number) => string; point?: ReactNode }) {
  const x = L[0]!, now = within(x, useTimeValue(clock, () => pictureOf(clock)))
  return <Slider name={name} v={+((valueAt({ ...x, held: undefined }, of, now - x.start) - zero) * by).toFixed(2)} {...rest} live={(v) => { clock.a.pause(); hold({ [of]: v / by + zero }) }} change={(v) => put(L, { [of]: v / by + zero }, now, clock)} />
}

/** The same as a small number. */
function ValueField({ L, of, clock, by, zero = 0, ...rest }: { L: Placed[]; of: Property; name: string; sign?: string; unit?: string; clock: PlayClock; /** what 1 is in the field */ by: number; /** the value that is 0 there */ zero?: number; min: number; max: number }) {
  const x = L[0]!, now = within(x, useTimeValue(clock, () => pictureOf(clock)))
  return <NumberField v={(valueAt(x, of, now - x.start) - zero) * by} {...rest} live={(v) => { clock.a.pause(); hold({ [of]: v / by + zero }) }} change={(v) => put(L, { [of]: v / by + zero }, now, clock)} cancel={() => sketch(null)} />
}

export function Movement({ L, p, clock }: { L: Placed[]; p: Video; clock: PlayClock }) {
  const x = L[0]!, one = L.length === 1, now = useTimeValue(clock, () => pictureOf(clock)), points = one ? pointsOf(x) : [], here = points.find((k) => k.at === now), before = points.findLast((k) => k.at < now), after = points.find((k) => k.at > now)
  const go = (n: number) => { clock.a.pause(); clock.mentions((n + 0.02) / FPS) }
  const point = (of: Property[], name: string) => one && <PointButton x={x} of={of} name={name} clock={clock} />
  const k = aspectOf(p), of = { L, clock }
  const percent = (v: number) => `${Math.round(v)}%`
  const [first] = L, pose = poseAt({ ...first!, held: undefined }, 0), onMain = first!.track === "main", scale = !onMain && L.every((y) => y.media) ? OVER : 1, isUsualNow = !L.some(isMoving) && (onMain ? isStill(pose) : isPlain({ ...pose, scale: pose.scale / scale }))
  const back = () => edit({ do: "set", ids: L.map((y) => y.id), ...(onMain && { x: 0.5, y: 0.5 }), scale, rotation: 0, opacity: 1 }, { do: "animate", ids: L.map((y) => y.id) })
  return <Group id="movement" name={$t`Movement`} value={isUsualNow ? "" : L.every((y) => y.follows && !y.follows.by_hand) ? $t`Follows the clicks` : L.some(isMoving) ? $t`Moves` : $t`Moved`} reset={back}>
    <div className="heMotions" role="group" aria-label={$t`Movement`}>
      {MOTIONS.map(([motion, icon, name]) => <button type="button" className="gh sq" key={motion} data-tip={name} aria-label={name} onClick={() => void edit({ do: "animate", ids: L.map((y) => y.id), motion })}><Icon n={icon} /></button>)}
      <button type="button" className="gh sq" data-tip={$t`No movement`} aria-label={$t`No movement`} disabled={!L.some(isMoving)} onClick={() => void edit({ do: "animate", ids: L.map((y) => y.id) })}><Icon n="x" /></button>
    </div>
    {L.every(canFollow) && <FollowClicks L={L} />}
    <Row name={$t`Place`}><ValueField {...of} of="x" name={$t`Left and right`} sign="X" by={k.w} zero={0.5} min={-5.5 * k.w} max={5.5 * k.w} /><ValueField {...of} of="y" name={$t`Up and down`} sign="Y" by={k.h} zero={0.5} min={-5.5 * k.h} max={5.5 * k.h} />{point(["x", "y"], $t`Place`)}{L.every((y) => y.track === "main") && !L.every(isUsual) && <button type="button" className="gh sq" data-tip={$t`Fill the frame again`} aria-label={$t`Fill the frame again`} onClick={() => void fillAgain(L)}><Icon n="fit" /></button>}</Row>
    <Row name={$t`Zoom|movement`}><ValueField {...of} of="scale" name={$t`Zoom|movement`} unit="%" by={100} min={10} max={1000} />{point(["scale"], $t`Zoom|movement`)}</Row>
    <Row name={$t`Turn|movement`}><ValueField {...of} of="rotation" name={$t`Turn|movement`} unit="°" by={1} min={-3600} max={3600} />{point(["rotation"], $t`Turn|movement`)}</Row>
    <ValueSlider L={L} of="opacity" name={$t`Opacity`} clock={clock} by={100} min={0} max={100} step={1} text={percent} point={point(["opacity"], $t`Opacity`)} />
    {points.length > 0 && <Row name={$t`Points`}>
      <button type="button" className="gh sq hePrev" data-tip={$t`Previous point`} aria-label={$t`Previous point`} disabled={!before} onClick={() => before && go(before.at)}><Icon n="chevron" /></button>
      <button type="button" className="gh sq heNext" data-tip={$t`Next point`} aria-label={$t`Next point`} disabled={!after} onClick={() => after && go(after.at)}><Icon n="chevron" /></button>
      {here && after && <Menu aria-label={$t`How it goes on from here`} align="end" items={(Object.keys(EASES) as Ease[]).map((k) => ({ id: k, label: EASES[k], textValue: EASES[k], kind: "radio" as const, checked: here.ease === k }))} onSelect={(i) => void edit({ do: "key", id: x.id, at: here.at, ease: i.id as Ease })}
        trigger={<button type="button" className="bsp_" data-tip={$t`How it goes on from here`}><span>{EASES[here.ease]}</span><Icon n="textV" /></button>} />}
    </Row>}
  </Group>
}
