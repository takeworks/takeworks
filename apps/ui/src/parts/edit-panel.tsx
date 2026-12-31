// Edit panel in Studio: edit the selected item directly on the image, without going through the agent
import { useRef, type ReactNode } from "react"
import { FinerStyle } from "./finer-style"
import { WINDOWS } from "@/lib/platform"
import { Menu } from "@/components/ui/knowns/menu"
import { dropEdit, deselect, manual_edits, pickParent, pickItem, currentEdit, undoEdit, itemName, redoEdit, useEdits, resetItem, STYLE } from "@/lib/edits"
import { notify, useStore } from "@/lib/store"
import type { ManualEdit, Moved, PictureItem, Video } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { Icon } from "./icon"
import { sendPictures } from "./attachments"
import { CellButton } from "./cell-button"
import { ColorRows } from "./color-rows"
import { movedNow } from "@/lib/thing-points"
import { ThingPoint, ThingPointRow, type OnTimeline } from "./by-hand/thing-points"

const FONT = [["", $t`Original`], ["TW BeVietnam", "Be Vietnam Pro"], ["TW BeVietnam Medium", "Be Vietnam Pro Medium"], ["TW Anton", "Anton"], ["TW Phudu", "Phudu"], ["TW Fraunces", "Fraunces"], ["TW SpaceGrotesk", "Space Grotesk"], ["TW PatrickHand", "Patrick Hand"], ["TW JetBrainsMono", "JetBrains Mono"], ["'Avenir Next',sans-serif", "Avenir Next"], ["'Helvetica Neue',sans-serif", "Helvetica Neue"], ["ui-rounded,sans-serif", $t`Rounded`], ["Georgia,serif", "Georgia"], ["Menlo,monospace", "Menlo"]] as const

export const SettingRow = ({ name, children }: { name: string; children: ReactNode }) => <div className="bsh_"><span>{name}</span><div>{children}</div></div>
function NumberBox({ name, v, change, tail = "" }: { name: string; v: number; change: (n: number) => void; tail?: string }) {
  return <label className="bso_"><span>{name}</span><input type="number" step={1} value={Math.round(v)} onChange={(e) => { const n = e.currentTarget.valueAsNumber; if (Number.isFinite(n)) change(n) }} />{tail && <em>{tail}</em>}</label>
}
export function Slider({ name, v, a, b, step = 1, change, tail, point }: { step?: number; /** sets a point for it */ point?: ReactNode; name: string; v: number; a: number; b: number; change: (n: number) => void; tail: string }) {
  return <SettingRow name={name}><input type="range" aria-label={name} min={a} max={b} step={step} value={Math.min(b, Math.max(a, v))} style={{ "--v": `${((Math.min(b, Math.max(a, v)) - a) / (b - a)) * 100}%` } as React.CSSProperties} onChange={(e) => change(+e.currentTarget.value)} /><output>{Math.round(v)}{tail}</output>{point}</SettingRow>
}
const listChanges = (o: ManualEdit) => [o.hidden && $t`hidden`, o.t != null && $t`text`, (o.x || o.y) && $t`position`, o.s != null && $t`size`, (o.m || o.cs) && $t`color`, o.f && $t`font`, o.a && $t`alignment`, o.r && $t`rotation`, o.o != null && $t`opacity`, o.keys && $t`movement`, o.u && $t`photo`, o.b != null && $t`corners`, STYLE.some((k) => o[k] != null) && $t`style`].filter(Boolean).join(", ")

export function EditPanel({ p, bare, line }: { /** where it has points */ line?: OnTimeline; p: Video; /** where the timeline has the buttons to undo */ bare?: boolean }) {
  const item = useEdits((s) => s.item), L = useEdits((s) => s.L), lost = useEdits((s) => s.lost), hasUndo = useEdits((s) => s.undo.length > 0), hasRedo = useEdits((s) => s.redo.length > 0)
  const lock = p.running ? $t`The agent is working. You can edit by hand once it’s done.` : p.review ? $t`Keep or discard the pending change first.` : ""
  return (
    <div className="bs_" role="tabpanel" aria-label={$t`Edit|by hand`}>
      <div className="bst_">
        {item ? <Item key={item.i} m={item} L={L} p={p} lock={lock} line={line} /> : <EditedBadge L={L} lost={lost} lock={lock} />}
      </div>
      {!bare && <footer className="bsf_">
        <CellButton music={$t`Undo|step`} shortcut={WINDOWS ? "Ctrl+Z" : "⌘Z"} icon={<Icon n="undo" />} disabled={!hasUndo || !!lock} onClick={undoEdit} />
        <CellButton music={$t`Redo`} shortcut={WINDOWS ? "Ctrl+Shift+Z" : "⇧⌘Z"} className="flipped_" icon={<Icon n="undo" />} disabled={!hasRedo || !!lock} onClick={redoEdit} />
        <small>{L.length ? $t`${L.length} edit(s)` : ""}</small>
      </footer>}
    </div>
  )
}

function EditedBadge({ L, lost, lock }: { L: ManualEdit[]; lost: string[]; lock: string }) {
  return <>
    <p className="bsn_">{lock || $t`Click text, a photo or any object in the picture to edit it. Changes show right away and don’t use your agent.`}</p>
    {L.length > 0 && <ul className="bsd_">{L.map((o) => (
      <li key={o.i} data-lost={lost.includes(o.i) ? "" : undefined}>
        <button type="button" disabled={o.i === "cap" || o.hidden === 1 || lost.includes(o.i)} onClick={() => pickItem(o.i)}><b>{o.i === "cap" ? $t`All captions` : itemName(o)}</b><small>{lost.includes(o.i) ? $t`No longer in the picture` : listChanges(o)}</small></button>
        <CellButton music={o.hidden ? $t`Show again` : $t`Remove this edit`} icon={<Icon n={o.hidden ? "inspect" : "x"} />} disabled={!!lock} onClick={() => dropEdit(o.i)} />
      </li>))}</ul>}
  </>
}

function Item({ m, L, p, lock, line }: { line?: OnTimeline; m: PictureItem; L: ManualEdit[]; p: Video; lock: string }) {
  const o = currentEdit(L, m) ?? ({} as Partial<ManualEdit>), cellT = currentEdit(L, m, "t"), fileInput = useRef<HTMLInputElement>(null), hasPicture = useStore((s) => s.p?.id)
  const point = (of: Moved[], name: string) => line && m.k !== "captions" && <ThingPoint m={m} of={of} name={name} line={line} />, now = (k: Moved) => movedNow(o, m, k)
  const accept = () => document.querySelector<HTMLElement>(".cmp textarea")?.focus({ preventScroll: true })
  const replacePicture = async (f?: File) => {
    if (!f) return
    try { const [a] = await sendPictures(p.id, [{ k: 0, file: f, url: "" }]); if (a && hasPicture === p.id) manual_edits({ u: a.f }) } catch (e) { notify((e as Error).message) }
  }
  const head = <header className="bsm_"><div><b>{itemName({ ...m, label: "" })}</b><small>{m.label && m.k !== "visuals" ? m.label : m.shared ? $t`In all scenes` : m.scene}</small></div><CellButton music={$t`Clear`} shortcut="Esc" icon={<Icon n="x" />} onClick={deselect} /></header>
  if (m.k === "3d") return <>{head}
    <p className="bsn_">{$t`This is a 3D or film scene, drawn as one picture, so its objects can’t be moved by hand. Tell the agent what to change.`}</p>
    <button type="button" className="sub sm" onClick={accept}><Icon n="chat" />{$t`Ask the agent`}</button></>
  const ownerReady = m.k === "text" || m.k === "captions"
  if (m.ground) return <>{head}
    <p className="bsn_">{lock || (m.ground === "page" ? $t`This lies behind every scene. Its color changes in the whole video.` : $t`This is what the scene is drawn on.`)}</p>
    <fieldset disabled={!!lock}><ColorRows m={m} o={o} />
      <div className="bsk_"><button type="button" className="sub sm" disabled={!currentEdit(L, m)} onClick={() => resetItem(m)}>{$t`Reset`}</button></div></fieldset></>
  return <>{head}
    {lock && <p className="bsn_">{lock}</p>}
    <fieldset disabled={!!lock}>
      {ownerReady && m.t != null && <label className="bsc_"><span>{m.k === "captions" ? $t`Text of this caption` : $t`Content`}</span>
        <textarea rows={2} maxLength={400} defaultValue={cellT?.t ?? m.t.trim()} onChange={(e) => manual_edits({ t: e.currentTarget.value }, "text")} />
        {m.k === "captions" && <small>{$t`Changes the text on screen only. The voice stays the same.`}</small>}</label>}
      {ownerReady && m.t == null && <p className="bsn_">{$t`This text is animated word by word, so it can’t be retyped here. Ask the agent to change it.`}</p>}
      {m.k === "captions" && <h4>{$t`Style of all captions`}</h4>}
      {m.k === "picture" && <SettingRow name={$t`Photo`}><button type="button" className="sub sm" onClick={() => fileInput.current!.click()}>{$t`Replace photo`}</button><input type="file" ref={fileInput} accept="image/*,.heic,.heif" hidden onChange={(e) => { void replacePicture(e.target.files?.[0]); e.target.value = "" }} /></SettingRow>}
      {ownerReady && <SettingRow name={$t`Font`}><Menu aria-label={$t`Font`} align="end" items={FONT.map(([id, name]) => ({ id: id || "origin", label: name, textValue: name, kind: "radio" as const, checked: (o.f ?? "") === id }))} onSelect={(i) => manual_edits({ f: i.id === "origin" ? undefined : i.id })}
        trigger={<button type="button" className="bsp_"><span>{FONT.find(([i]) => i === (o.f ?? ""))?.[1]}</span><Icon n="textV" /></button>} /></SettingRow>}
      <ColorRows m={m} o={o} />
      {ownerReady && !m.v && <SettingRow name={$t`Align`}><div className="bsa_" role="group" aria-label={$t`Align`}>{([["left", $t`Left`], ["center", $t`Center`], ["right", $t`Right`]] as const).map(([k, t]) => <button type="button" key={k} aria-pressed={o.a === k} onClick={() => manual_edits({ a: o.a === k ? undefined : k })}>{t}</button>)}</div></SettingRow>}
      <Slider name={$t`Size`} v={now("s") * 100} a={20} b={300} tail="%" point={point(["s"], $t`Size`)} change={(n) => manual_edits({ s: n === 100 ? undefined : n / 100 }, "installed")} />
      <Slider name={$t`Rotate`} v={now("r")} a={-180} b={180} tail="°" point={point(["r"], $t`Rotate`)} change={(n) => manual_edits({ r: n || undefined }, "rotate")} />
      {m.k !== "captions" && <Slider name={$t`Opacity`} v={now("o") * 100} a={0} b={100} tail="%" point={point(["o"], $t`Opacity`)} change={(n) => manual_edits({ o: n === 100 ? undefined : n / 100 }, "opacity")} />}
      {(m.k === "picture" || (m.k === "visuals" && !m.v)) && <Slider name={$t`Corners`} v={o.b ?? m.b ?? 0} a={0} b={200} tail="" change={(n) => manual_edits({ b: n }, "discard")} />}
      <SettingRow name={$t`Move`}><NumberBox name="X" v={now("x")} change={(n) => manual_edits({ x: n || undefined }, "x")} /><NumberBox name="Y" v={now("y")} change={(n) => manual_edits({ y: n || undefined }, "y")} />{point(["x", "y"], $t`Move`)}</SettingRow>
      <FinerStyle m={m} o={o} />
      {line && m.k !== "captions" && <ThingPointRow m={m} line={line} />}
      <div className="bsk_">
        {m.parent && <button type="button" className="sub sm" onClick={pickParent}>{$t`Select group`}</button>}
        {currentEdit(L, m, "hidden")?.hidden ? <button type="button" className="sub sm" onClick={() => manual_edits({ hidden: undefined })}>{$t`Show again`}</button> : <button type="button" className="sub sm" onClick={() => { manual_edits({ hidden: 1 }); deselect() }}>{$t`Hide`}</button>}
        <button type="button" className="sub sm" disabled={!currentEdit(L, m) && !cellT} onClick={() => { resetItem(m); deselect() }}>{$t`Reset`}</button>
      </div>
    </fieldset>
  </>
}
