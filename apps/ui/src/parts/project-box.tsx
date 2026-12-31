// Project: one per channel. The dialog only asks for a name and one optional sentence, the rest lives in the Style tab.
import { useLayoutEffect, useRef, useState, type FormEvent } from "react"
import { createPortal } from "react-dom"
import { notify, patch, go, send } from "@/lib/store"
import type { Project } from "@/lib/types"
import { useBox } from "./use-box"
import { $t } from "@/lib/i18n"

/** after: what to do with the new project. Without it, its page opens. */
export function ProjectBox({ d: old, done, after }: { d?: Project; done: () => void; after?: (id: string) => void }) {
  const { d, exit, ruler } = useBox(done), o = useRef<HTMLInputElement>(null), [ask, setAsk] = useState(false), [script, setError] = useState(""), [busy, setBusy] = useState(false)
  useLayoutEffect(() => { o.current!.focus() }, [])
  const save = async (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault()
    if (busy) return
    setBusy(true); setError("")
    const f = new FormData(e.currentTarget)
    try {
      const j = await send<{ id: string; ds: Project[] }>("projects", { name: f.get("name"), ...(old ? { id: old.id } : { who: f.get("who") }) })
      patch({ projectList: j.ds }); exit(() => { done(); if (!old) { if (after) after(j.id); else { patch({ libraryTab: "style" }); go("project/" + j.id) } } })
    } catch (e) { setError((e as Error).message); setBusy(false) }
  }
  const remove = async () => {
    setBusy(true)
    try { const j = await send<{ ds: Project[] }>("projects", { id: old!.id, remove: true }); exit(() => { done(); patch({ projectList: j.ds }); go("start") }); notify($t`Deleted project ${old!.name}. Its videos are still in All videos`) } catch (e) { setError((e as Error).message); setBusy(false); setAsk(false) }
  }
  return createPortal(
    <dialog className="sm_ projectName_" {...ruler} ref={d} aria-label={old ? $t`Rename project` : $t`New project`}>
      <form onSubmit={save}>
        <h2>{old ? $t`Rename project` : $t`New project`}</h2>
        {!old && <p>{$t`One project per channel. Its videos keep the same style.`}</p>}
        <label>{$t`Project name`}<input name="name" ref={o} maxLength={40} required defaultValue={old?.name} placeholder={$t`Example: Before You Quit`} autoComplete="off" /></label>
        {!old && <label>{$t`Who it's for and how it sounds`}<textarea name="who" rows={2} maxLength={400} placeholder={$t`For example: busy people. Talk like a friend, never lecture`} /><small>{$t`Optional. You can add it any time.`}</small></label>}
        <div className="err" role="alert" hidden={!script}>{script}</div>
        <footer>
          {ask ? <><span>{$t`Delete this project? Its videos stay.`}</span><button type="button" className="gh" autoFocus onClick={() => setAsk(false)}>{$t`Keep`}</button><button type="button" className="gh dangerBtn_" disabled={busy} onClick={remove}>{$t`Delete`}</button></>
            : <>{old && <button type="button" className="gh oldBtn_" onClick={() => setAsk(true)}>{$t`Delete`}</button>}<button type="button" className="gh" onClick={() => exit()}>{$t`Cancel`}</button><button className="primary" disabled={busy}>{old ? $t`Save` : $t`New project`}</button></>}
        </footer>
      </form>
    </dialog>, document.body)
}
