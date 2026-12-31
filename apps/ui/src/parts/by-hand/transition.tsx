// How one part goes over into the next: the button at each cut, and what can be set in the panel
import { Menu } from "@/components/ui/knowns/menu"
import { edit, pick } from "@/lib/editor"
import { decimal } from "@/lib/format"
import { FPS, nameOf, type Crossing, type Placed, type Way } from "@/lib/timeline"
import type { Video } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { Icon, type IconName } from "../icon"
import { Group } from "./group"
import { Slider } from "./look"

export const WAYS: [Way, IconName, string][] = [["cut", "wayCut", $t`No transition`], ["fade", "wayFade", $t`Fade|transition`], ["black", "wayBlack", $t`Through black`], ["slide", "waySlide", $t`Slide`], ["zoom", "wayZoom", $t`Zoom|transition`]]
const wayOf = (x: Placed): Way => x.transition?.way ?? "cut"
const blendOf = (x: Placed) => x.transition?.blend_sound !== false
/** Whether something on the video track comes before it. */
export const canCross = (x: Placed) => x.track === "main" && x.start > 0
export const crossTo = (L: Placed[], way: Way) => edit({ do: "transition", ids: L.map((x) => x.id), way })
const seconds = (n: number) => `${decimal(n / FPS)} s`

/** What stands still because its file has no more pictures. */
function Held({ c, main }: { c: Crossing; main: Placed[] }) {
  const name = (id: string) => { const x = main.find((y) => y.id === id); return x ? nameOf(x.file) : "" }, [after, before] = c.held
  return <>
    {after > 0 && <p className="heHint">{$t`${name(c.after)} has nothing left after this cut, so its last picture stands still for ${decimal(after / FPS)} seconds. Shorten its end to avoid that.`}</p>}
    {before > 0 && <p className="heHint">{$t`${name(c.id)} has nothing left before this cut, so its first picture stands still for ${decimal(before / FPS)} seconds. Shorten its start to avoid that.`}</p>}
  </>
}

export function TransitionPanel({ L, p, main }: { L: Placed[]; p: Video; main: Placed[] }) {
  const x = L[0]!, way = wayOf(x), same = L.every((y) => wayOf(y) === way), blend = blendOf(x), sameBlend = L.every((y) => blendOf(y) === blend), name = WAYS.find(([k]) => k === way)![2], c = L.length === 1 ? p.crossings?.find((y) => y.id === x.id) : undefined, length = x.transition?.length ?? 0, all = main.filter(canCross)
  const isEverywhere = all.every((y) => wayOf(y) === way && (y.transition?.length ?? 0) === length && (way === "cut" || blendOf(y) === blend))
  return <Group id="transition" name={$t`Transition into this`} value={!same ? $t`Different|speeds` : way === "cut" ? "" : `${name}, ${seconds(length)}`} reset={() => crossTo(L, "cut")}>
    <div className="heMotions" role="group" aria-label={$t`Transition into this`}>
      {WAYS.map(([k, icon, what]) => <button key={k} type="button" className="gh sq" data-tip={what} aria-label={what} aria-pressed={same && k === way} onClick={() => void crossTo(L, k)}><Icon n={icon} /></button>)}
      <button type="button" className="gh sq" data-tip={$t`Use it at every cut`} aria-label={$t`Use it at every cut`} disabled={!same || isEverywhere} onClick={() => void edit({ do: "transition", ids: all.map((y) => y.id), way, ...(length ? { length } : {}), ...(way !== "cut" ? { blend_sound: blend } : {}) })}><Icon n="wayAll" /></button>
    </div>
    {way !== "cut" && same && <>
      <Slider name={$t`Length`} v={length} min={6} max={60} step={2} text={seconds} change={(n) => void edit({ do: "transition", ids: L.map((y) => y.id), length: n })} />
      <label className="heMute"><input type="checkbox" checked={blend} ref={(el) => { if (el) el.indeterminate = !sameBlend }} onChange={(e) => void edit({ do: "transition", ids: L.map((y) => y.id), blend_sound: e.target.checked })} />{$t`Blend the sound`}</label>
    </>}
    {c && c.end - c.start < length && <p className="heHint">{$t`One of the two parts is short, so it only takes ${decimal((c.end - c.start) / FPS)} seconds.`}</p>}
    {c && <Held c={c} main={main} />}
  </Group>
}

/** Sits on the cut before an item. */
export function CutButton({ x, left, seek }: { x: Placed; left: number; /** puts the playhead at a picture */ seek: (picture: number) => void }) {
  const way = wayOf(x), [, icon, name] = WAYS.find(([k]) => k === way)!, about = way === "cut" ? $t`Add a transition` : $t`Transition: ${name}`
  return <Menu aria-label={$t`Transition into this`} trigger={<button type="button" className="heTurn" data-set={way === "cut" ? undefined : ""} style={{ left }} data-tip={about} aria-label={about} onPointerDown={(e) => e.stopPropagation()}><Icon n={way === "cut" ? "plus" : icon} /></button>}
    items={WAYS.map(([k, n, what]) => ({ id: k, label: what, icon: <Icon n={n} /> }))} onSelect={(i) => { pick([x.id]); if (i.id !== "cut") seek(Math.max(0, x.start - FPS)); void crossTo([x], i.id as Way) }} />
}
