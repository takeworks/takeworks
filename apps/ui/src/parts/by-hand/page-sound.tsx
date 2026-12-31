// The sound of the scenes an agent drew, taken apart: voice and effects have a row each, like the music. Where only the finished mix is left, one row says so
import { useEffect, useState } from "react"
import { edit, pickPart, useEditor } from "@/lib/editor"
import { partFile } from "@/lib/page"
import { levelOf, USUAL, type PageSound, type Placed } from "@/lib/timeline"
import type { Video } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { Icon } from "../icon"
import { strip } from "./item-art"
import { Slider } from "./look"

export const PARTS: Record<PageSound, string> = { voice: $t`Voice`, effects: $t`Effects|sound`, whole: $t`Video sound` }
const ICONS = { voice: "chat", effects: "stream0", whole: "stream0" } as const
const ABOUT = $t`Only the finished sound of this video is there. Voice, music and effects were not kept apart, so they change together.`

/** Which parts are heard. `null` until that is known. A part that is silent from start to end has no row. */
export function useParts(p: Video, isHeard: boolean, isBefore: boolean): readonly PageSound[] | null {
  const [parts, setParts] = useState<{ key: string; there: readonly PageSound[] } | null>(null), key = !p.by_hand && isHeard ? partFile(p, "voice", isBefore) : ""
  useEffect(() => {
    if (!key) return
    let off = false
    const sounds = (part: "voice" | "effects") => strip(partFile(p, part, isBefore)).then((s) => s.peaks.some((v) => v > 0))
    Promise.all([sounds("voice"), sounds("effects")]).then(([voice, effects]) => [...(voice ? ["voice" as const] : []), ...(effects ? ["effects" as const] : [])], () => ["whole" as const]).then((there) => { if (!off) setParts({ key, there }) })
    return () => { off = true }
  }, [key])
  return key && parts?.key === key ? parts.there : null
}

/** The head of such a row: its name opens the volume, the icon next to it makes it silent. */
export function PartHead({ part, L, canChange }: { part: PageSound; L: Placed[]; canChange: boolean }) {
  const { volume, silent } = levelOf(L, part), name = PARTS[part], isOn = useEditor((s) => s.part === part), about = silent ? $t`Sound on` : $t`Mute this row`
  return <span className="heName" data-part={part} data-on={isOn ? "" : undefined}>
    <button type="button" className="hePart" data-long={part === "whole" ? "" : undefined} aria-pressed={isOn} disabled={!canChange} data-tip={part === "whole" ? ABOUT : $t`${name}: change its volume`} onPointerDown={(e) => e.stopPropagation()} onClick={() => pickPart(part)}><Icon n={ICONS[part]} /><span>{name}</span>{volume !== 1 && !silent && <small>{Math.round(volume * 100)}%</small>}</button>
    <span className="heMarks"><button type="button" className="gh sq" aria-pressed={silent} aria-label={`${name}: ${about}`} data-tip={about} disabled={!canChange} onPointerDown={(e) => e.stopPropagation()} onClick={() => void edit({ do: "page_sound", part, silent: !silent })}><Icon n={silent ? "mute" : "stream0"} /></button></span>
  </span>
}

/** Its volume, in the panel. */
export function PartPanel({ part, L }: { part: PageSound; L: Placed[] }) {
  const now = levelOf(L, part), isUsual = now.volume === 1 && !now.silent
  return <div className="heLook">
    <header><b>{PARTS[part]}</b><small>{$t`In all scenes`}</small>{!isUsual && <button type="button" className="gh sq" data-tip={$t`Back to usual`} aria-label={$t`${PARTS[part]}: back to usual`} onClick={() => void edit({ do: "page_sound", part, ...USUAL })}><Icon n="undo" /></button>}</header>
    {part === "whole" && <p className="heHint">{ABOUT}</p>}
    <Slider name={$t`Volume`} v={Math.round(now.volume * 100)} max={200} step={5} text={(v) => `${v}%`} change={(v) => void edit({ do: "page_sound", part, volume: v / 100 })} />
    <label className="heMute"><input type="checkbox" checked={now.silent} onChange={(e) => void edit({ do: "page_sound", part, silent: e.target.checked })} />{$t`Mute`}</label>
  </div>
}
