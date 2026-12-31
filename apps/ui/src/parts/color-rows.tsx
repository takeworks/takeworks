// Every color a thing in the picture is made of, each with its own row. Where there is none to change, it says why
import { manual_edits } from "@/lib/edits"
import type { ManualEdit, OwnColor, PartColor, PictureItem } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { SettingRow } from "./edit-panel"
import { Icon } from "./icon"

const COLORS = ["#ffffff", "#111111", "#ffd447", "#ff7a3d", "#ff4d4d", "#b18cff"]
const NAMES = { f: $t`Fill|color`, e: $t`Edge|color`, t: $t`Words|color` }
const isWhole = (c: OwnColor) => c.at.length === 1 && !c.at[0]

/** One color for the whole thing is kept the way it always was (`m`). Everything finer goes into the list of parts. */
export function ColorRows({ m, o }: { m: PictureItem; o: Partial<ManualEdit> }) {
  const all = m.colors ?? [], main = m.k === "text" || m.k === "captions" ? "t" : "f", own = all.filter((c) => c.k === main)
  // see-through colors and grounds need the list, because only it keeps them see-through and in their place
  const simple = m.k === "captions" || (m.k !== "picture" && !m.ground && !own.some((c) => c.mixed) && (!!o.m || (own.length === 1 && isWhole(own[0]!) && own[0]!.o.length < 9)))
  const parts = simple ? all.filter((c) => c.k !== main && m.k !== "captions") : all
  const now = (c: OwnColor) => o.cs?.findLast((p) => p.k === c.k && p.at.includes(c.at[0]!)), shown = (c: OwnColor) => (now(c)?.m ?? (c.k === main && c.mixed ? o.m : undefined) ?? c.hue ?? c.o).slice(0, 7), isSet = (c: OwnColor) => !!now(c) || (c.k === main && !!c.mixed && !!o.m)
  const set = (c: OwnColor, color?: string, keeps = !!c.see || !now(c) || !!now(c)!.g) => {
    const rest = (o.cs ?? []).map((p) => (p.k === c.k ? { ...p, at: p.at.filter((x) => !c.at.includes(x)) } : p)).filter((p) => p.at.length), next: PartColor[] = color ? [...rest, { k: c.k, at: c.at, m: color + c.o.slice(7), ...(c.mixed && keeps ? { g: true } : {}) }] : rest
    // a color from before gradients were kept (`m`) covers the whole thing: it goes when it is set anew
    manual_edits({ cs: next.length ? next : undefined, ...(c.mixed && c.k === main && o.m ? { m: undefined } : {}) }, `color ${c.k} ${c.at[0]}`)
  }
  if (!simple && !parts.length) return <p className="bsn_">{m.k === "picture" ? $t`A photo has no color to set. Replace it, or ask the agent for another look.` : $t`Nothing in it has a color of its own. Ask the agent to change how it looks.`}</p>
  // one plain color is a choice of its own, and only where nothing shines through
  const solid = parts.filter((c) => c.mixed && !c.see && now(c)), keep = (g: boolean) => manual_edits({ cs: o.cs!.map((p) => (solid.some((c) => now(c) === p) ? { k: p.k, at: p.at, m: p.m, ...(g ? { g } : {}) } : p)) })
  const counts = { f: 0, e: 0, t: 0 }; for (const c of parts) counts[c.k]++
  const name = (k: PartColor["k"]) => (parts.length + +simple === 1 ? $t`Color` : NAMES[k])
  return <>
    {simple && <Row name={parts.length ? NAMES[main] : $t`Color`} color={o.m ?? (own[0]?.o || m.color)} change={(c) => manual_edits({ m: c }, "templates")} reset={o.m ? () => manual_edits({ m: undefined }) : undefined} />}
    {(["f", "e", "t"] as const).map((k) => counts[k] === 1 ? parts.filter((c) => c.k === k).map((c) => <Row key={k} name={name(k)} color={shown(c)} mixed={!!c.mixed && !isSet(c)} change={(v) => set(c, v)} reset={isSet(c) ? () => set(c) : undefined} />)
      : counts[k] > 1 && <SettingRow key={k} name={NAMES[k]}><div className="bsw_">{parts.filter((c) => c.k === k).map((c) => <Well key={c.at[0]} color={shown(c)} about={c.at.length > 1 ? $t`Color of ${c.at.length} parts` : $t`Color of one part`} change={(v) => set(c, v)} />)}</div>
        {parts.some((c) => c.k === k && isSet(c)) && <Usual reset={() => { const cs = o.cs?.filter((p) => p.k !== k); manual_edits({ cs: cs?.length ? cs : undefined, ...(k === main && o.m ? { m: undefined } : {}) }) }} />}</SettingRow>)}
    {parts.some((c) => c.mixed && !isSet(c)) && <p className="bsn_">{$t`A gradient takes the color you pick and stays a gradient.`}</p>}
    {solid.length > 0 && <label className="heMute"><input type="checkbox" checked={solid.every((c) => now(c)!.g)} onChange={(e) => keep(e.target.checked)} />{$t`Keep the gradient`}</label>}
  </>
}

function Row({ name, color, mixed, change, reset }: { name: string; color?: string; mixed?: boolean; change: (c: string) => void; reset?: () => void }) {
  return <SettingRow name={name}><div className="bsw_">{COLORS.map((c) => <button type="button" key={c} style={{ background: c }} aria-label={`${name}: ${c}`} aria-pressed={!mixed && color === c} onClick={() => change(c)} />)}
    <Well color={color} about={$t`Other color`} change={change} /></div>{reset && <Usual reset={reset} />}</SettingRow>
}
const Well = ({ color, about, change }: { color?: string; about: string; change: (c: string) => void }) => <label data-tip={about} style={{ background: color || undefined }}><input type="color" aria-label={about} value={color || "#ffffff"} onChange={(e) => change(e.currentTarget.value)} /></label>
const Usual = ({ reset }: { reset: () => void }) => <button type="button" className="gh sq bsu_" data-tip={$t`Back to usual`} aria-label={$t`Back to usual`} onClick={reset}><Icon n="undo" /></button>
