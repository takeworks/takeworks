// Right-click a video or project anywhere in the list
import { useLayoutEffect, useRef, useState, type FormEvent, type ReactElement } from "react"
import { WINDOWS } from "@/lib/platform"
import { createPortal } from "react-dom"
import { Menu, type MenuSection } from "@/components/ui/knowns/menu"
import { hasTimeline, notify, setProject, go, read, call, send, loadList, useStore, goHome, view } from "@/lib/store"
import type { Project, VideoBrief } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { Icon } from "./icon"
import { LeadText } from "./pick"
import { makeAspectCopy, otherAspectItem } from "./aspect-picker"
import { ProjectBox } from "./project-box"
import { useBox } from "./use-box"

function RenameBox({ p, done }: { p: VideoBrief; done: () => void }) {
  const { d, exit, ruler } = useBox(done), o = useRef<HTMLInputElement>(null), [script, setError] = useState(""), [busy, setBusy] = useState(false)
  useLayoutEffect(() => o.current!.select(), [])
  const save = async (e: FormEvent) => {
    e.preventDefault()
    if (busy) return
    setBusy(true)
    try { await send(`${p.id}/rename`, { name: o.current!.value }); void loadList(); exit() } catch (e) { setError((e as Error).message); setBusy(false) }
  }
  return createPortal(<dialog className="sm_" {...ruler} ref={d} aria-label={$t`Rename video`}><form onSubmit={save}>
    <h2>{$t`Rename video`}</h2>
    <label>{$t`Name|video`}<input ref={o} maxLength={80} required defaultValue={p.name} autoComplete="off" /></label>
    <div className="err" role="alert" hidden={!script}>{script}</div>
    <footer><button type="button" className="gh" onClick={() => exit()}>{$t`Cancel`}</button><button className="primary" disabled={busy}>{$t`Save`}</button></footer>
  </form></dialog>, document.body)
}
function Delete({ p, done }: { p: VideoBrief; done: () => void }) {
  const { d, exit, ruler } = useBox(done), [script, setError] = useState(""), [busy, setBusy] = useState(false)
  const remove = async (e: FormEvent) => {
    e.preventDefault()
    if (busy) return
    setBusy(true)
    try { await send(`${p.id}/remove`, {}); exit(() => { done(); if (read().id === p.id) go("video"); void loadList(); notify($t`Moved to Trash`) }) } catch (e) { setError((e as Error).message); setBusy(false) }
  }
  return createPortal(<dialog className="sm_" {...ruler} ref={d} aria-label={$t`Delete video`}><form onSubmit={remove}>
    <h2>{$t`Delete this video?`}</h2>
    <p>{$t`“${p.name}” and all its files will go to the Trash.`}</p>
    <div className="err" role="alert" hidden={!script}>{script}</div>
    <footer><button type="button" className="gh" autoFocus onClick={() => exit()}>{$t`Keep`}</button><button className="primary" disabled={busy}>{$t`Move to Trash`}</button></footer>
  </form></dialog>, document.body)
}

export function VideoMenu({ p, children }: { p: VideoBrief; children: ReactElement }) {
  const L = useStore((s) => s.projectList), [box, setBox] = useState<"" | "name" | "remove">("")
  const items: MenuSection[] = [
    { id: "open", items: [...(p.error && !p.needs_user ? [{ id: "retry", label: $t`Retry`, icon: <Icon n="renew" /> }] : []), { id: "chat", label: $t`Open`, icon: <Icon n={hasTimeline(p) ? "cut" : "chat"} /> }, ...(hasTimeline(p) ? [] : [{ id: "studio", label: $t`Open in Studio`, icon: <Icon n="shortcut" />, disabled: !p.done }]),
      ...(p.mp4 != null ? [{ id: "open_video", label: $t`Play MP4`, icon: <Icon n="play" /> }, { id: "reveal_video", label: WINDOWS ? $t`Show in folder` : $t`Show in Finder`, icon: <Icon n="open" /> }] : [])] },
    { id: "edit", items: [
      { id: "name", label: $t`Rename`, icon: <Icon n="but" /> },
      { id: "openProject", label: $t`Move to project`, icon: <Icon n="open" />, items: [{ id: "da:", label: $t`No project`, icon: <Icon n="x" />, kind: "radio", checked: !p.project }, ...L.map((d) => ({ id: "da:" + d.id, label: d.name, icon: <LeadText name={d.name} />, kind: "radio" as const, checked: d.id === p.project }))] },
      ...(p.by_hand ? [] : [{ id: "aspect", label: $t`Make another frame`, icon: <Icon n="grid" />, disabled: !p.done || p.running, items: otherAspectItem(p) }])] },
    { id: "remove-group", items: [{ id: "remove", label: $t`Delete`, icon: <Icon n="trash" />, danger: true, disabled: p.running }] },
  ]
  const choices = (i: string) => {
    if (i === "chat" || i === "studio") { go("v/" + p.id); setTimeout(() => view(i), 60) }
    else if (i === "retry") void call(`${p.id}/next`, {}).then(() => loadList(), () => {})
    else if (i === "name" || i === "remove") setBox(i)
    else if (i.startsWith("da:")) void call(`${p.id}/project`, { project: i.slice(3) || null }).then(() => loadList(), () => {})
    else if (i === "open_video" || i === "reveal_video") void call(`${p.id}/${i}`, {}).catch(() => {})
    else void makeAspectCopy(p, i)
  }
  return <><Menu openOn="contextmenu" aria-label={p.name} trigger={children} items={items} onSelect={(i) => choices(i.id)} />
    {box === "name" && <RenameBox p={p} done={() => setBox("")} />}{box === "remove" && <Delete p={p} done={() => setBox("")} />}</>
}
export function ProjectMenu({ d, children }: { d: Project; children: ReactElement }) {
  const [manual_edits, setEdit] = useState(false)
  return <><Menu openOn="contextmenu" aria-label={d.name} trigger={children} items={[{ id: "open", label: $t`Open`, icon: <Icon n="open" /> }, { id: "fresh", label: $t`New video in this project`, icon: <Icon n="plus" /> }, { id: "manual_edits", label: $t`Rename or delete`, icon: <Icon n="but" /> }]}
    onSelect={(i) => { if (i.id === "open") go("project/" + d.id); else if (i.id === "fresh") { setProject(d.id); goHome() } else setEdit(true) }} />
    {manual_edits && <ProjectBox d={d} done={() => setEdit(false)} />}</>
}
