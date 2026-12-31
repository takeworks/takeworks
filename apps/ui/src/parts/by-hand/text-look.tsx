// How the words on the picture look. What is chosen applies to every text that is selected
import { useEffect, useRef, useState, type ReactNode } from "react"
import { Menu } from "@/components/ui/knowns/menu"
import { edit, set, sketch } from "@/lib/editor"
import { missingIn, pictureOf, useChoices } from "@/lib/lettering"
import type { Look, Placed, Text } from "@/lib/timeline"
import type { Video } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { Icon } from "../icon"
import { Group } from "./group"
import { Slider } from "./look"

const COLORS = ["#ffffff", "#141312", "#f8c93a", "#ff7a3d", "#ff4d4d", "#b18cff"]
const NAMES: Record<string, string> = { title: $t`Title|look`, plain: $t`Plain|look`, label: $t`Label|look`, poster: $t`Poster|look`, quote: $t`Quote|look`, note: $t`Note|look` }

/** What a look to start from sets of a text. */
export const paintOf = ({ font, color, background, outline, shadow }: Text) => ({ font, color, background: background ?? null, outline: outline ?? null, shadow: shadow ?? null })

/** Shadow, and the room between letters and lines. For texts and captions alike. */
export function Finer({ t, change }: { t: Text; change: (look: Look, done?: boolean) => void }) {
  const spacing = Math.round((t.spacing ?? 0) * 100), leading = Math.round((t.leading ?? 1) * 100)
  return <>
    <Colours name={$t`Shadow|text`} none value={t.shadow ?? null} change={(shadow, done) => change({ shadow }, done)} />
    <Group id="spacing" name={$t`Spacing|text`} value={[spacing !== 0 && $t`Letters ${spacing}%`, leading !== 100 && $t`Lines ${leading}%`].filter(Boolean).join(", ")} reset={() => change({ spacing: 0, leading: 1 })}>
      <Slider name={$t`Between letters`} v={spacing} min={-5} max={50} step={1} text={(v) => `${v}%`} change={(v) => change({ spacing: v / 100 })} live={(v) => change({ spacing: v / 100 }, false)} />
      <Slider name={$t`Between lines`} v={leading} min={70} max={200} step={5} text={(v) => `${v}%`} change={(v) => change({ leading: v / 100 })} live={(v) => change({ leading: v / 100 }, false)} />
    </Group>
  </>
}

export const Row = ({ name, children }: { name: string; children: ReactNode }) => <div className="bsh_"><span>{name}</span><div>{children}</div></div>

/** A few colours and any other one. `null`: none at all. */
export function Colours({ name, value, none, black, change }: { name: string; value: string | null; none?: boolean; /** the usual black instead of the soft one of letters */ black?: boolean; change: (c: string | null, done: boolean) => void }) {
  const field = useRef<HTMLInputElement>(null), last = useRef(change); last.current = change
  // the window says "input" while a colour is looked for, and "change" once it is chosen
  useEffect(() => { const e = field.current!, f = () => last.current(e.value, true); e.addEventListener("change", f); return () => e.removeEventListener("change", f) }, [])
  const colours = black ? ["#000000", ...COLORS.filter((c) => c !== "#141312")] : COLORS
  return <Row name={name}><div className="bsw_" role="group" aria-label={name}>
    {none && <button type="button" className="heNo" aria-label={$t`None|colour`} data-tip={$t`None|colour`} aria-pressed={!value} onClick={() => change(null, true)} />}
    {colours.map((c) => <button type="button" key={c} style={{ background: c }} aria-label={c} aria-pressed={value === c} onClick={() => change(c, true)} />)}
    <label data-tip={$t`Other color`} style={{ background: value && !colours.includes(value) ? value : undefined }}><input ref={field} type="color" aria-label={$t`Other color`} value={value ?? "#ffffff"} onChange={(e) => change(e.currentTarget.value, false)} /></label>
  </div></Row>
}

export function FontPicker({ font, change }: { font: string; change: (font: string) => void }) {
  const L = useChoices()?.fonts ?? []
  return <Row name={$t`Font`}><Menu aria-label={$t`Font`} align="end" items={L.map((f) => ({ id: f.font, label: f.name, textValue: f.name, kind: "radio" as const, checked: f.font === font }))} onSelect={(i) => change(i.id)}
    trigger={<button type="button" className="bsp_"><span>{L.find((f) => f.font === font)?.name}</span><Icon n="textV" /></button>} /></Row>
}

/** The words themselves. They are seen on the picture while they are typed. */
function Content({ x }: { x: Placed }) {
  const t = x.text!, [own, setOwn] = useState<string | null>(null), last = useRef(own)
  last.current = own
  const done = () => {
    const words = last.current?.trim()
    if (last.current === null) return
    last.current = null
    if (words && words !== t.words) void edit({ do: "set", ids: [x.id], words }); else sketch(null)
    setOwn(null)
  }
  const leave = useRef(done); leave.current = done
  useEffect(() => () => leave.current(), [])
  return <label className="bsc_"><span>{$t`Content`}</span>
    <textarea rows={2} maxLength={600} value={own ?? t.words} onChange={(e) => { setOwn(e.target.value); if (e.target.value.trim()) sketch({ words: e.target.value.trim() }, [x.id]) }} onBlur={done} onKeyDown={(e) => { if (e.key === "Escape" && own !== null) { e.stopPropagation(); last.current = null; setOwn(null); sketch(null) } }} /></label>
}

export function TextLook({ p, L }: { p: Video; L: Placed[] }) {
  const choices = useChoices(), x = L[0]!, t = x.text!, [missing, setMissing] = useState("")
  const change = (look: Look, done = true) => { if (done) void set(look); else sketch(look) }
  const url = pictureOf(p, t)
  useEffect(() => { let here = true; void missingIn(url).then((s) => { if (here) setMissing(s) }); return () => { here = false } }, [url])
  const same = (a: Text) => JSON.stringify(paintOf(a)) === JSON.stringify(paintOf(t))
  return <>
    {L.length === 1 && <Content key={x.id} x={x} />}
    {missing && <p className="heFail">{$t`These characters cannot be shown on the picture: ${missing}`}</p>}
    <div className="heStyles" role="group" aria-label={$t`Style|text`}>{choices?.styles.map(({ style, text }) => (
      <button type="button" key={style} aria-pressed={same(text)} aria-label={NAMES[style]} data-tip={NAMES[style]} onClick={() => change(paintOf(text))}><img src={pictureOf({ ...p, aspect: undefined }, { ...text, words: "Aa", size: 100 })} alt="" /></button>
    ))}</div>
    <FontPicker font={t.font} change={(font) => change({ font })} />
    <Slider name={$t`Size`} v={Math.round(t.size)} min={24} max={300} step={2} text={String} change={(size) => change({ size })} live={(size) => change({ size }, false)} />
    <Colours name={$t`Color`} value={t.color} change={(c, done) => change({ color: c! }, done)} />
    <Colours name={$t`Box|text`} none value={t.background ?? null} change={(background, done) => change({ background }, done)} />
    <Colours name={$t`Edge|text`} none value={t.outline ?? null} change={(outline, done) => change({ outline }, done)} />
    <Row name={$t`Align`}><div className="bsa_" role="group" aria-label={$t`Align`}>{([["left", $t`Left`], ["center", $t`Center`], ["right", $t`Right`]] as const).map(([k, name]) => <button type="button" key={k} aria-pressed={t.align === k} onClick={() => change({ align: k })}>{name}</button>)}</div></Row>
    <Finer t={t} change={change} />
  </>
}
