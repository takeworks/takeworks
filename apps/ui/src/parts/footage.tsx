// Footage: the files the user brings. One grid, used by the library tab and by the picker inside a video.
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type FormEvent, type ReactElement, type ReactNode, type Ref } from "react"
import { createPortal } from "react-dom"
import { Button } from "@/components/ui/knowns/button"
import { Menu } from "@/components/ui/knowns/menu"
import { SegmentedControl } from "@/components/ui/knowns/segmented-control"
import { mmss } from "@/lib/format"
import { leave } from "@/lib/motion"
import { ACCEPT, addClips, chooseFolderAgain, editClip, levels, linkFolders, loadClips, moveFolder, scopeName, stem, unlinkFolder, visible, type Clip, type LinkedFolder } from "@/lib/footage"
import { notify, go, carry, useStore, goHome } from "@/lib/store"
import type { Project } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { CellButton } from "./cell-button"
import { Icon } from "./icon"
import { LeadText } from "./pick"
import { List } from "./common"
import { useBox } from "./use-box"

const ICON = { video: "shortcut", image: "picture", audio: "stream0" } as const
const size = (n: number) => (n > 1e9 ? `${(n / 1e9).toFixed(1)} GB` : n > 1e6 ? `${Math.round(n / 1e6)} MB` : `${Math.max(1, Math.round(n / 1e3))} KB`)

/** Name and source of one file. */
function Details({ c, done }: { c: Clip; done: () => void }) {
  const { d, exit, ruler } = useBox(done), o = useRef<HTMLInputElement>(null), [busy, setBusy] = useState(false)
  useLayoutEffect(() => o.current!.select(), [])
  const save = async (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault()
    if (busy) return
    setBusy(true)
    const f = new FormData(e.currentTarget)
    if (await editClip(c.id, { name: String(f.get("name")), credit: String(f.get("credit")) })) exit(); else setBusy(false)
  }
  return createPortal(<dialog className="sm_" {...ruler} ref={d} aria-label={$t`Name and credit`}><form onSubmit={save}>
    <h2>{$t`Name and credit`}</h2>
    <label>{$t`File name`}<input name="name" ref={o} maxLength={110} required defaultValue={stem(c.name)} autoComplete="off" /></label>
    <label>{$t`Credit`}<input name="credit" maxLength={200} defaultValue={c.credit} placeholder={$t`For example: Photo by Lan, used with permission`} autoComplete="off" /><small>{$t`The agent shows this small on screen whenever the file appears.`}</small></label>
    <footer><button type="button" className="gh" onClick={() => exit()}>{$t`Cancel`}</button><button className="primary" disabled={busy}>{$t`Save`}</button></footer>
  </form></dialog>, document.body)
}

function Remove({ c, done }: { c: Clip; done: () => void }) {
  const { d, exit, ruler } = useBox(done), [busy, setBusy] = useState(false)
  const typeIn = async (e: FormEvent) => { e.preventDefault(); if (busy) return; setBusy(true); if (await editClip(c.id, { remove: true })) exit(); else setBusy(false) }
  return createPortal(<dialog className="sm_" {...ruler} ref={d} aria-label={$t`Remove this file?`}><form onSubmit={typeIn}>
    <h2>{$t`Remove this file?`}</h2>
    <p>{c.source ? $t`“${c.name}” leaves TakeWorks. Videos that already use it keep working.` : $t`“${c.name}” leaves TakeWorks. The original on your computer stays, and videos that already use it keep working.`}</p>
    <footer><button type="button" className="gh" autoFocus onClick={() => exit()}>{$t`Keep`}</button><button className="primary" disabled={busy}>{$t`Remove|footage`}</button></footer>
  </form></dialog>, document.body)
}

/** Watch or listen before using it. */
export function Preview({ c, done }: { c: Clip; done: () => void }) {
  const { d, exit, ruler } = useBox(done), src = `/footage/${c.id}/file`
  return createPortal(<dialog className="ftView" {...ruler} ref={d} aria-label={c.name} onClick={(e) => { if (e.target === e.currentTarget) exit() }}>
    {c.kind === "video" ? <video src={src} poster={`/footage/${c.id}/thumb`} controls autoPlay playsInline /> : c.kind === "image" ? <img src={src} alt={c.name} /> : <audio src={src} controls autoPlay />}
    <footer><div><b>{c.name}</b><small>{[c.seconds ? mmss(c.seconds) : "", c.w ? `${c.w}×${c.h}` : "", size(c.size), c.credit].filter(Boolean).join(" · ")}</small></div>{c.source?.startsWith("https://") && <a className="gh" href={c.source} target="_blank" rel="noreferrer noopener">{$t`Open original`}</a>}<button type="button" className="gh" autoFocus onClick={() => exit()}>{$t`Close`}</button></footer>
  </dialog>, document.body)
}

/** Right-click: move it to another level, rename, remove. `here` is the open video, which can take the file for itself. */
function ClipMenu({ c, here, children }: { c: Clip; here?: string; children: ReactElement }) {
  const L = useStore((s) => s.projectList), [open, setOpen] = useState<"" | "see" | "edit" | "drop">(""), close = () => setOpen("")
  const own = c.scope.startsWith("video:") ? c.scope : here ? `video:${here}` : ""
  const linked = !!c.folder
  return <><Menu openOn="contextmenu" aria-label={c.name} trigger={children} items={[
    { id: "a", items: [{ id: "see", label: c.kind === "audio" ? $t`Preview|sound` : $t`Preview|file`, icon: <Icon n="play" /> }, ...(here ? [] : [{ id: "new", label: $t`New video with this file`, icon: <Icon n="plus" />, disabled: c.scope.startsWith("video:") }])] },
    ...(linked ? [] : [{ id: "b", items: [
      { id: "edit", label: $t`Name and credit`, icon: <Icon n="but" /> },
      { id: "volume", label: $t`Available in`, icon: <Icon n="open" />, items: [
        { id: "all", label: $t`All projects`, icon: <Icon n="grid" />, kind: "radio" as const, checked: c.scope === "all" },
        ...L.map((d) => ({ id: `project:${d.id}`, label: d.name, icon: <LeadText name={d.name} />, kind: "radio" as const, checked: c.scope === `project:${d.id}` })),
        ...(own ? [{ id: own, label: own === `video:${here}` ? $t`Only this video` : $t`Only “${scopeName(own)}”`, icon: <Icon n="shortcut" />, kind: "radio" as const, checked: c.scope === own }] : [])] }] }]),
    ...(linked ? [] : [{ id: "c", items: [{ id: "drop", label: $t`Remove|footage`, icon: <Icon n="trash" />, danger: true }] }]),
  ]} onSelect={(i) => {
    if (i.id === "see" || i.id === "edit" || i.id === "drop") setOpen(i.id)
    else if (i.id === "new") { carry.idea = `@${c.name} `; if (c.scope.startsWith("project:")) go("project/" + c.scope.slice(8)); setTimeout(goHome) }
    else if (i.id !== c.scope) void editClip(c.id, { scope: i.id }).then((ok) => ok && notify($t`Moved to ${scopeName(i.id)}`))
  }} />
    {open === "see" && <Preview c={c} done={close} />}{open === "edit" && <Details c={c} done={close} />}{open === "drop" && <Remove c={c} done={close} />}</>
}

function Card({ c, here, label, pick, ref }: { c: Clip; here?: string; label?: string; pick?: (c: Clip) => void; ref?: Ref<HTMLElement> }) {
  const [see, setSee] = useState(false)
  return <><ClipMenu c={c} here={here}><button type="button" className="ftCard" data-kind={c.kind} ref={ref as Ref<HTMLButtonElement>} onClick={() => (pick ? pick(c) : setSee(true))}>
    <span>{c.kind === "audio" ? <Icon n="stream0" /> : <img src={`/footage/${c.id}/thumb`} alt="" loading="lazy" />}{!!c.seconds && <i>{mmss(c.seconds)}</i>}</span>
    <b title={c.name}>{stem(c.name)}</b>{label && <small>{label}</small>}
  </button></ClipMenu>{see && <Preview c={c} done={() => setSee(false)} />}</>
}

const Grid = ({ L, ...o }: { L: Clip[]; here?: string; pick?: (c: Clip) => void; label?: (c: Clip) => string }) => (
  <div className="ftGrid"><List ds={L} lock={(c) => c.id} go={leave}>{(c) => <Card c={c} here={o.here} pick={o.pick} label={o.label?.(c)} />}</List></div>
)

/** `bare`: only the plus, the words are its tip. */
export function AddButton({ scope, then, children, variant, bare }: { scope: string; then?: (L: Clip[]) => void; children: string; variant?: "secondary"; bare?: boolean }) {
  const f = useRef<HTMLInputElement>(null), adding = useStore((s) => s.adding)
  return <><Button size="sm" variant={variant} type="button" loading={!!adding} icon={<Icon n="plus" />} aria-label={children} data-tip={bare ? children : undefined} onClick={() => f.current!.click()}>{adding ? `${Math.round(adding.part * 100)}%` : bare ? null : children}</Button>
    <input type="file" ref={f} accept={ACCEPT} multiple hidden onChange={(e) => { const F = [...(e.target.files ?? [])]; e.target.value = ""; if (F.length) void addClips(F, scope).then(then) }} /></>
}

/** Link a folder: its files stay where they are. */
function LinkButton({ scope }: { scope: string }) {
  const busy = useStore((s) => s.linking)
  return <Button size="sm" variant="secondary" type="button" loading={busy} icon={<Icon n="open" />} onClick={() => void linkFolders(scope)}>{$t`Link a folder`}</Button>
}

/** A linked folder. When it is gone, it says so and can be chosen again. */
function FolderCard({ f, on, pick, label }: { f: LinkedFolder; on?: boolean; pick: () => void; label?: string }) {
  const L = useStore((s) => s.projectList), ready = f.state === "ready"
  return <div className="fdCard" data-on={on ? "" : undefined} data-off={ready ? undefined : ""}>
    <button type="button" aria-pressed={on} disabled={!ready} onClick={pick} data-tip={f.path}><Icon n="open" /><span><b>{f.name}</b><small>{ready ? [f.is_cut_off ? $t`First ${f.files} files` : $t`${f.files} file(s)`, label].filter(Boolean).join(" · ") : f.state === "denied" ? $t`No access` : $t`Not found`}</small></span></button>
    {!ready && <Button size="sm" variant="secondary" type="button" onClick={() => void chooseFolderAgain(f.id)}>{$t`Choose again`}</Button>}
    <Menu aria-label={$t`Options for ${f.name}`} align="end" trigger={<CellButton music={$t`More actions`} icon={<Icon n="dots" />} />} items={[
      { id: "use", label: $t`New video with this folder`, icon: <Icon n="plus" />, disabled: !ready || f.scope.startsWith("video:") },
      { id: "in", label: $t`Available in`, icon: <Icon n="open" />, items: [{ id: "all", label: $t`All projects`, icon: <Icon n="grid" />, kind: "radio" as const, checked: f.scope === "all" }, ...L.map((d) => ({ id: `project:${d.id}`, label: d.name, icon: <LeadText name={d.name} />, kind: "radio" as const, checked: f.scope === `project:${d.id}` }))] },
      { id: "again", label: $t`Choose again`, icon: <Icon n="renew" /> },
      { id: "unlink", label: $t`Unlink`, icon: <Icon n="x" />, danger: true, description: $t`Nothing in the folder is deleted` },
    ]} onSelect={(i) => {
      if (i.id === "use") { carry.idea = `@${f.name} `; if (f.scope.startsWith("project:")) go("project/" + f.scope.slice(8)); setTimeout(goHome) }
      else if (i.id === "again") void chooseFolderAgain(f.id)
      else if (i.id === "unlink") void unlinkFolder(f.id).then((ok) => ok && notify($t`Unlinked “${f.name}”. The folder itself is untouched`))
      else if (i.id !== f.scope) void moveFolder(f.id, i.id).then((ok) => ok && notify($t`Moved to ${scopeName(i.id)}`))
    }} />
  </div>
}

/** Dropping files anywhere on the page adds them to the level that is open. */
function useDrop(scope: string) {
  const [over, setOver] = useState(false)
  useEffect(() => {
    let n = 0
    const a = new AbortController(), o = { signal: a.signal }, has = (e: DragEvent) => !!e.dataTransfer?.types.includes("Files")
    addEventListener("dragenter", (e) => { if (has(e) && ++n) setOver(true) }, o)
    addEventListener("dragleave", (e) => { if (has(e) && --n <= 0) { n = 0; setOver(false) } }, o)
    addEventListener("drop", (e) => { if (!has(e)) return; e.preventDefault(); n = 0; setOver(false); 
      // a page never learns where a dropped folder is, so the system asks for it
      const D = [...e.dataTransfer!.items].map((x) => x.webkitGetAsEntry?.()).filter((x) => x?.isDirectory).map((x) => x!.name), F = [...e.dataTransfer!.files].filter((f) => !D.includes(f.name))
      if (F.length) void addClips(F, scope)
      if (D.length) { notify($t`Choose “${D[0]!}” in the next window to link it`); void linkFolders(scope) }
    }, o)
    return () => a.abort()
  }, [scope])
  return over
}

/** The files of one project, for its Footage tab. Without a project, every file there is, labelled with where it can be used. */
export function FootageTab({ d }: { d?: Project }) {
  const all = useStore((s) => s.clips), scope = d ? `project:${d.id}` : "all", over = useDrop(scope), [kind, setKind] = useState(""), folders = useStore((s) => s.folders), [inside, setInside] = useState("")
  const shown = folders.filter((f) => !d || f.scope === scope || f.scope === "all"), at = shown.find((f) => f.id === inside && f.state === "ready")
  useEffect(() => { void loadClips() }, [])
  const L = useMemo(() => all.filter((c) => (!kind || c.kind === kind) && (c.folder ?? "") === (at?.id ?? "")).sort((a, b) => b.added - a.added), [all, kind, at?.id])
  const mine = L.filter((c) => c.scope === scope), shared = d ? L.filter((c) => c.scope === "all") : []
  return <div className={`ft_${over ? " over" : ""}`}>
    <header>
      <SegmentedControl size="sm" aria-label={$t`File type`} value={kind} onValueChange={setKind} options={[{ value: "", label: $t`All` }, { value: "video", label: "Video" }, { value: "image", label: $t`Photo` }, { value: "audio", label: $t`Audio` }]} />
      <div><LinkButton scope={scope} /><AddButton scope={scope} variant="secondary">{$t`Add files`}</AddButton></div>
    </header>
    {shown.length > 0 && <div className="fdRow">{shown.map((f) => <FolderCard key={f.id} f={f} on={at?.id === f.id} label={!d || f.scope === "all" ? scopeName(f.scope) : undefined} pick={() => setInside(at?.id === f.id ? "" : f.id)} />)}</div>}
    {at ? L.length ? <Grid L={L} /> : <p className="ftNone">{kind ? $t`Nothing of this type in the folder` : $t`No clips, pictures or music in this folder yet. New files show up here by themselves.`}</p> : d ? <>
      {mine.length ? <Grid L={mine} /> : <p className="ftNone">{$t`Drop clips, pictures or music here. Every video in ${d.name} can use them.`}</p>}
      {shared.length > 0 && <><h2>{$t`From all projects`}</h2><Grid L={shared} /></>}
    </> : L.length ? <Grid L={L} label={(c) => scopeName(c.scope)} /> : <p className="ftNone">{$t`Drop clips, pictures or music here. Every project can use them.`}</p>}
  </div>
}

/** Inside a video or on the home page: pick a file and its @name goes into the message. */
export function FootagePicker({ video, project, pick, done }: { video?: string; project?: string | null; pick: (c: { name: string }) => void; done: () => void }) {
  const { d, exit, ruler } = useBox(done), all = useStore((s) => s.clips), linked = useStore((s) => s.folders), S = levels(video, project), [q, setQ] = useState("")
  useEffect(() => { void loadClips() }, [])
  const folders = linked.filter((f) => S.includes(f.scope) && f.state === "ready" && f.name.toLowerCase().includes(q.trim().toLowerCase()))
  const V = visible(all, S).filter((c) => c.name.toLowerCase().includes(q.trim().toLowerCase())), take = (c: { name: string }) => exit(() => { done(); pick(c) })
  const title = (s: string) => (s === "all" ? $t`From all projects` : s.startsWith("video:") ? $t`Only this video` : scopeName(s))
  return createPortal(<dialog className="ftPick" {...ruler} ref={d} aria-label="Footage" onClick={(e) => { if (e.target === e.currentTarget) exit() }}>
    <header><h2>Footage</h2><input value={q} onChange={(e) => setQ(e.target.value)} placeholder={$t`Search by name`} aria-label={$t`Search by name`} />
      <AddButton scope={S[0]} then={(L) => { if (L.length === 1) take(L[0]) }}>{$t`Add files`}</AddButton></header>
    <div>{folders.length > 0 && <section><h3>{$t`Folders`}</h3><div className="fdRow">{folders.map((f) => <div className="fdCard" key={f.id}><button type="button" data-tip={f.path} onClick={() => take(f)}><Icon n="open" /><span><b>{f.name}</b><small>{$t`${f.files} file(s), the agent picks`}</small></span></button></div>)}</div></section>}
      {V.length ? S.map((s) => { const L = V.filter((c) => c.scope === s); return L.length > 0 && <section key={s}><h3>{title(s)}</h3><Grid L={L} here={video} pick={take} /></section> })
      : <p className="ftNone">{q ? $t`No file with that name` : $t`Nothing here yet. Add your own clips, pictures or music for the agent to use.`}</p>}</div>
  </dialog>, document.body)
}
export const clipIcon = (c: Clip) => ICON[c.kind]
