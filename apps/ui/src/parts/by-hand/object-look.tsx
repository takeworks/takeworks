// Simple objects: which one, its colours, its edge and its size
import { Menu } from "@/components/ui/knowns/menu"
import { set, sketch } from "@/lib/editor"
import { FIGURES, isLine, SIDES, type Dash, type Figure } from "@/lib/layers"
import type { Look, Placed } from "@/lib/timeline"
import { $t } from "@/lib/i18n"
import { SegmentedControl } from "@/components/ui/knowns/segmented-control"
import { Icon } from "../icon"
import { hasCorners } from "./drawing"
import { Slider } from "./look"
import { NumberField } from "./number-field"
import { Colours, Row } from "./text-look"

const ALL = Object.keys(FIGURES) as Figure[]

/** The button in the toolbar. */
export function ObjectButton({ disabled, add }: { disabled: boolean; add: (look: Look) => unknown }) {
  const items = [...ALL.slice(0, 1).map((f) => ({ id: f as string, name: FIGURES[f], icon: f })), { id: "round", name: $t`Round rectangle`, icon: "roundRectangle" as const }, ...ALL.slice(1).map((f) => ({ id: f as string, name: FIGURES[f], icon: f }))]
  return <Menu aria-label={$t`Put an object on the picture`} items={items.map((x) => ({ id: x.id, label: x.name, textValue: x.name, icon: <Icon n={x.icon} /> }))} onSelect={(i) => void add(i.id === "round" ? { figure: "rectangle", round: 0.35 } : { figure: i.id as Figure, ...(i.id === "bubble" && { round: 0.35 }) })}
    trigger={<button type="button" className="gh sq" disabled={disabled} data-tip={$t`Put an object on the picture`} aria-label={$t`Put an object on the picture`}><Icon n="object" /></button>} />
}

export function ObjectLook({ L }: { L: Placed[] }) {
  const x = L[0]!, s = x.shape!, lines = L.every((y) => isLine(y.shape!)), boxes = L.every((y) => !isLine(y.shape!)), change = (look: Look, done = true) => { if (done) void set(look); else sketch(look) }
  const side = (of: "wide" | "tall", name: string, sign: string) => <NumberField name={name} sign={sign} v={s[of]} min={SIDES[0]} max={SIDES[1]} live={(v) => sketch({ [of]: v })} change={(v) => void set({ [of]: v })} cancel={() => sketch(null)} />
  return <>
    <div className="heMotions" role="group" aria-label={$t`Object|look`}>{ALL.map((f) => <button type="button" className="gh sq" key={f} data-tip={FIGURES[f]} aria-label={FIGURES[f]} aria-pressed={s.figure === f} onClick={() => void set({ figure: f })}><Icon n={f} /></button>)}</div>
    {boxes && <Colours name={$t`Fill|object`} none value={s.fill ?? null} change={(fill, done) => change({ fill }, done)} />}
    {boxes && !!s.fill && <Colours name={$t`Blend to`} none value={s.fill_to ?? null} change={(fill_to, done) => change({ fill_to, ...(fill_to && !s.fill_to && { fill_angle: 90 }) }, done)} />}
    {boxes && !!s.fill && !!s.fill_to && <Slider name={$t`Direction`} v={Math.round(s.fill_angle ?? 0)} max={345} step={15} text={(v) => `${v}°`} live={(fill_angle) => sketch({ fill_angle })} change={(fill_angle) => void set({ fill_angle })} />}
    <Colours name={lines ? $t`Color` : $t`Edge|color`} none={boxes} value={s.edge ?? null} change={(edge, done) => change({ edge }, done)} />
    {!!s.edge && <Slider name={$t`Thickness`} v={Math.round(s.thick)} min={1} max={80} step={1} text={String} live={(thick) => sketch({ thick })} change={(thick) => void set({ thick })} />}
    {!!s.edge && <div className="heFit"><span>{$t`Line|style`}</span><SegmentedControl size="sm" aria-label={$t`Line|style`} value={s.dash ?? "solid"} onValueChange={(v) => void set({ dash: v as Dash })} options={[{ value: "solid", label: $t`Solid` }, { value: "dashed", label: $t`Dashed` }, { value: "dotted", label: $t`Dotted` }]} /></div>}
    <Colours name={$t`Shadow`} none value={s.under ?? null} change={(under, done) => change({ under }, done)} />
    {L.every((y) => hasCorners(y.shape!)) && <Slider name={$t`Round corners`} v={Math.round((x.round ?? 0) * 100)} max={100} step={1} text={(v) => `${v}%`} live={(v) => sketch({ round: v / 100 })} change={(v) => void set({ round: v / 100 })} />}
    <Row name={lines ? $t`Length` : $t`Size`}>{side("wide", $t`Width`, lines ? "" : "W")}{boxes && side("tall", $t`Height`, "H")}</Row>
  </>
}
