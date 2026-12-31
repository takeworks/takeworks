// Under the idea box: which project the video goes into and what it will follow. Can be skipped for one video.
import { useState } from "react"
import { Popover } from "@/components/ui/knowns/popover"
import { patch, setProject, go } from "@/lib/store"
import type { Project } from "@/lib/types"
import { useLines } from "@/lib/style"
import { $t } from "@/lib/i18n"
import { Icon } from "./icon"
import { LeadText } from "./pick"

export function StyleChip({ d, skip, setSkip }: { d?: Project; skip: boolean; setSkip: (v: boolean) => void }) {
  const [open, setOpen] = useState(false), { own, shared, who } = useLines(d), any = !!who || own.length + shared.length > 0
  if (!d && !any) return null
  const edit = () => { setOpen(false); patch({ libraryTab: "style" }); go(d ? "project/" + d.id : "video") }
  return <div className="styleRow_"><span className="styleChip_">
    <Popover open={open} onOpenChange={setOpen} align="center" className="stPop" aria-label={$t`This video will follow`} trigger={
      <button type="button" className="stChip">{d ? <LeadText name={d.name} /> : <Icon n="but" />}{d ? d.name : $t`Your style`}{skip && any && <em>{$t`style off`}</em>}<Icon n="chevron" /></button>}>
      <b>{$t`This video will follow`}</b>
      {skip || !any ? <p>{any ? $t`The app's defaults. This video skips your style.` : $t`This project has no style yet.`}</p> : <ul>{who && <li>{who}</li>}{own.map((r) => <li key={r.id}>{r.t}</li>)}{shared.map((r) => <li key={r.id} className="dim">{r.t}</li>)}</ul>}
      <footer>{any && <button type="button" className="gh sm" onClick={() => setSkip(!skip)}>{skip ? $t`Use the style again` : $t`Skip for this video`}</button>}<button type="button" className="gh sm" onClick={edit}>{any ? $t`Edit` : $t`Add a style`}</button></footer>
    </Popover>
    {d && <button type="button" className="stOut" aria-label={$t`No project`} data-tip={$t`No project`} onClick={() => setProject(null)}><Icon n="x" /></button>}
  </span></div>
}
