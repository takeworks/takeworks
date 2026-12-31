// How a thing in a drawn scene looks beyond its color, font and place: its letters, its edge and shadow, and its light
import { manual_edits } from "@/lib/edits"
import type { ManualEdit, PictureItem } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { Group } from "./by-hand/group"
import { Colours } from "./by-hand/text-look"
import { SettingRow, Slider } from "./edit-panel"
import { Icon } from "./icon"

type Edited = Partial<ManualEdit>
/** What can have an edge of its own. A drawing of several shapes has many. */
const SHAPE = /^(rect|circle|ellipse|path|polygon|polyline|line)$/
const without = (...of: (keyof ManualEdit)[]) => manual_edits(Object.fromEntries(of.map((k) => [k, undefined])))
/** A color, and none when it is taken away. Looking for one is a single step to undo. */
const color = (of: "shadow" | "plate" | "outline" | "border") => (c: string | null, done: boolean) => { if (c || done) manual_edits({ [of]: c ?? undefined }, of) }
const percent = (v?: number) => Math.round((v ?? 0) * 100)

export function FinerStyle({ m, o }: { m: PictureItem; o: Edited }) {
  const words = m.k === "text" || m.k === "captions", own = m.own
  // where the page drew an edge, its color has a row of its own already
  const canBorder = m.k === "picture" || (m.k === "visuals" && (!m.v || SHAPE.test(m.g ?? "")) && !m.colors?.some((c) => c.k === "e")), hasEdge = words || canBorder
  const isLit = o.light != null || o.contrast != null || o.saturation != null || o.blur != null
  return <>
    {words && own && <Group id="letters" name={$t`Letters`} value={[o.weight != null && $t`Weight ${o.weight}`, o.italic && $t`Italic`, o.upper && $t`Capitals`, (o.spacing != null || o.leading != null) && $t`Spacing|text`].filter(Boolean).join(", ")} reset={() => without("weight", "italic", "upper", "spacing", "leading")}>
      <Slider name={$t`Weight`} v={o.weight ?? own.weight} a={100} b={900} step={100} tail="" change={(n) => manual_edits({ weight: n === own.weight ? undefined : n }, "weight")} />
      <SettingRow name={$t`Style`}><div className="bsa_" role="group" aria-label={$t`Style`}>
        <button type="button" aria-pressed={o.italic ?? own.italic} onClick={() => { const v = !(o.italic ?? own.italic); manual_edits({ italic: v === own.italic ? undefined : v }) }}><i>{$t`Italic`}</i></button>
        <button type="button" aria-pressed={o.upper ?? own.upper} onClick={() => { const v = !(o.upper ?? own.upper); manual_edits({ upper: v === own.upper ? undefined : v }) }}>{$t`Capitals`}</button>
      </div></SettingRow>
      <Slider name={$t`Letter gap`} v={percent(o.spacing ?? own.spacing)} a={-10} b={60} tail="%" change={(n) => manual_edits({ spacing: n / 100 }, "spacing")} />
      {!m.v && <Slider name={$t`Line gap`} v={percent(o.leading ?? own.leading)} a={70} b={220} tail="%" change={(n) => manual_edits({ leading: n / 100 }, "leading")} />}
    </Group>}
    <Group id="edge" name={hasEdge ? $t`Edge and shadow` : $t`Shadow`} value={[(o.outline || o.border) && $t`Edge|color`, o.plate && $t`Box|text`, o.shadow && $t`Shadow`].filter(Boolean).join(", ")} reset={() => without("outline", "outline_width", "border", "border_width", "plate", "shadow")}>
      {words && <Colours name={$t`Edge|text`} none value={o.outline ?? null} change={color("outline")} />}
      {words && o.outline && <Slider name={$t`Thickness`} v={o.outline_width ?? 6} a={1} b={30} tail="" change={(n) => manual_edits({ outline_width: n }, "outline_width")} />}
      {canBorder && <Colours name={$t`Edge|color`} none value={o.border ?? null} change={color("border")} />}
      {canBorder && o.border && <Slider name={$t`Thickness`} v={o.border_width ?? 8} a={1} b={80} tail="" change={(n) => manual_edits({ border_width: n }, "border_width")} />}
      {m.k === "text" && !m.v && <Colours name={$t`Box|text`} none value={o.plate ?? null} change={color("plate")} />}
      <Colours name={$t`Shadow`} none value={o.shadow ?? null} change={color("shadow")} />
    </Group>
    {m.k !== "captions" && <Group id="light" name={$t`Light and blur`} value={[isLit && $t`Changed|colour`, (o.mirror_x || o.mirror_y) && $t`Mirrored`].filter(Boolean).join(", ")} reset={() => without("light", "contrast", "saturation", "blur", "mirror_x", "mirror_y")}>
      {([["light", $t`Light|colour`], ["contrast", $t`Contrast`], ["saturation", $t`Saturation`]] as const).map(([k, name]) => <Slider key={k} name={name} v={percent(o[k])} a={-100} b={100} tail="" change={(n) => manual_edits({ [k]: n ? n / 100 : undefined }, k)} />)}
      <Slider name={$t`Blur`} v={o.blur ?? 0} a={0} b={40} tail="" change={(n) => manual_edits({ blur: n || undefined }, "blur")} />
      {!words && <SettingRow name={$t`Mirror`}><div className="heMotions" role="group" aria-label={$t`Mirror`}>
        <button type="button" className="gh sq" data-tip={$t`Swap left and right`} aria-label={$t`Swap left and right`} aria-pressed={!!o.mirror_x} onClick={() => manual_edits({ mirror_x: o.mirror_x ? undefined : true })}><Icon n="mirror" /></button>
        <button type="button" className="gh sq heUp" data-tip={$t`Swap up and down`} aria-label={$t`Swap up and down`} aria-pressed={!!o.mirror_y} onClick={() => manual_edits({ mirror_y: o.mirror_y ? undefined : true })}><Icon n="mirror" /></button>
      </div></SettingRow>}
    </Group>}
  </>
}
