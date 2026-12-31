// Result at the end of the conversation: one card, one open button. Rarely used actions are in the three-dot button
import { useState } from "react"
import { exportVideo, saveCopy, savedIn } from "@/lib/export-video"
import { Menu } from "@/components/ui/knowns/menu"
import { mmss, decimal } from "@/lib/format"
import { hasText, aspectStyle } from "@/lib/aspect"
import { work } from "@/lib/store"
import { FPS, lengthOf, placed } from "@/lib/timeline"
import type { Video } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { Icon } from "./icon"
import { KeepUsing } from "./step-list"
import { makeAspectCopy, otherAspectItem } from "./aspect-picker"
import { CellButton } from "./cell-button"
import { SaveTemplate } from "./save-template"

export function ResultCard({ p }: { p: Video }) {
  const [saving, setSaving] = useState(false)
  if (!p.mp4 || p.running || p.waiting || p.review) return null
  const picture = p.scenes?.[0]?.picture, g = p.package, hasPackage = !!g && (g.st !== "done" || g.version === (p.version ?? 0))
  return <div className="kq_">
    <div className="kqt_" style={aspectStyle(p)}>
      {picture ? <img src={`/p/${p.id}/shots/${picture}?${p.version}`} alt="" /> : <Icon n="shortcut" />}
      <div><b>{p.name}</b><small>{mmss(p.arranged ? lengthOf(placed(p.timeline!)) / FPS : p.duration)} · {hasText(p)} · {decimal(p.mp4.mb)} MB{p.saved && <span title={p.saved}> · {savedIn(p.saved)}</span>}</small></div>
      {!!p.scenes?.length && <button type="button" className="gh sm" onClick={() => setSaving(true)}>{$t`Save as skill`}</button>}
      <button type="button" className="sub sm" onClick={() => void work("open_video")}>{$t`Open`}</button>
      <Menu aria-label={$t`More actions`} align="end" trigger={<CellButton music={$t`More actions`} icon={<Icon n="dots" />} />}
        items={[
          { id: "v", label: $t`Video file`, items: [{ id: "save", label: $t`Save a copy` }, { id: "export", label: $t`Export again` }, { id: "package", label: $t`Keep editing in another app`, description: "Premiere, DaVinci Resolve, CapCut" }] },
          { id: "k", label: $t`Make another frame`, items: otherAspectItem(p) }]}
        onSelect={(i) => void (i.id === "save" ? saveCopy(p) : i.id === "export" ? exportVideo(p) : i.id === "package" ? work(i.id) : makeAspectCopy(p, i.id))} />
    </div>
    {saving && <SaveTemplate p={p} done={() => setSaving(false)} />}
    {hasPackage && <KeepUsing p={p} />}
  </div>
}
