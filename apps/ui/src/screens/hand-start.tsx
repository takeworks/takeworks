// The first screen when no agent is set up: a video from the user's own clips. It asks for nothing that this does not need.
import { useEffect, useRef, useState } from "react"
import { Button } from "@/components/ui/knowns/button"
import { ASPECTS } from "@/lib/aspect"
import { $t } from "@/lib/i18n"
import { call, carry, go, useStore } from "@/lib/store"
import { lacksTools } from "@/lib/has-agent"
import type { Video } from "@/lib/types"
import { ACCEPT } from "@/lib/footage"
import { AspectPicker } from "@/parts/aspect-picker"
import { FillInEntry } from "@/parts/fill-in-form"
import { BrandMark } from "@/parts/logo"

/** Makes an empty video and opens it. The files are put on its timeline. */
export async function editByHand(d: { title: string; aspect: string; project: string | null | undefined }, files: File[] = []) {
  const p = await call<Video>("create-by-hand", d)
  carry.files = files
  go("v/" + p.id)
}

export function HandStart() {
  const project = useStore((s) => s.openProject), noFfmpeg = useStore((s) => lacksTools(s.settings))
  const [aspect, setAspect] = useState(() => (ASPECTS[localStorage.skAspect] ? (localStorage.skAspect as string) : "9x16")), [opening, setOpening] = useState(false), [over, setOver] = useState(false)
  const start = async (files: File[] = []) => { if (opening) return; setOpening(true); try { await editByHand({ title: "", aspect, project }, files) } catch { setOpening(false) } }
  const last = useRef(start), chooser = useRef<HTMLInputElement>(null); last.current = start
  useEffect(() => {
    let n = 0
    const a = new AbortController(), o = { signal: a.signal }, has = (e: DragEvent) => !!e.dataTransfer?.types.includes("Files")
    addEventListener("dragenter", (e) => { if (has(e) && ++n) setOver(true) }, o)
    addEventListener("dragleave", (e) => { if (has(e) && --n <= 0) { n = 0; setOver(false) } }, o)
    addEventListener("drop", (e) => {
      if (!has(e)) return
      e.preventDefault(); n = 0; setOver(false)
      const folders = [...e.dataTransfer!.items].map((x) => x.webkitGetAsEntry?.()).filter((x) => x?.isDirectory).map((x) => x!.name), files = [...e.dataTransfer!.files].filter((f) => !folders.includes(f.name))
      if (files.length) void last.current(files)
    }, o)
    return () => a.abort()
  }, [])
  return (
    <div className="start center">
      <div className="top2 heStart" data-over={over ? "" : undefined}>
        <BrandMark c="homeMark_" />
        <h1>{$t`What's the story today?`}</h1>
        <div>
          <AspectPicker k={aspect} change={(k) => { localStorage.skAspect = k; setAspect(k) }} />
          <Button type="button" autoFocus loading={opening} onClick={() => chooser.current!.click()}>{$t`Add clips`}</Button>
          <Button type="button" variant="ghost" disabled={opening} onClick={() => void start()}>{$t`Start empty`}</Button>
          <input type="file" ref={chooser} accept={ACCEPT} multiple hidden onChange={(e) => { const F = [...(e.target.files ?? [])]; e.target.value = ""; if (F.length) void start(F) }} />
        </div>
        <p className="note">{$t`Or drop clips, photos and sounds here. Everything on the timeline works without AI.`}</p>
        <FillInEntry project={project} />
        {noFfmpeg && <div className="missing"><i className="cd" /><span>{$t`This computer needs ffmpeg to prepare clips and export videos.`}</span><button type="button" className="sub sm" onClick={() => go("settings")}>{$t`See what to install`}</button></div>}
        <button type="button" className="gh sm" onClick={() => go("settings")}>{$t`Connect an agent to have it edit with you`}</button>
      </div>
    </div>
  )
}
