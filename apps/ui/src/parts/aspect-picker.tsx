// Frame picker: at the start of a video, and when you want another frame version of a finished video
import { Menu, type MenuItem } from "@/components/ui/knowns/menu"
import { notify, go, call } from "@/lib/store"
import { ASPECTS, aspectName } from "@/lib/aspect"
import type { Video } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { Icon } from "./icon"
import { CellButton } from "./cell-button"

/** Small rectangle with the right aspect ratio, for picking by eye. */
export function FramePicture({ k }: { k: string }) {
  const { w, h } = ASPECTS[k]!, t = 13 / Math.max(w, h)
  return <svg className="hk_" viewBox="0 0 16 16" aria-hidden="true"><rect x={8 - (w * t) / 2} y={8 - (h * t) / 2} width={w * t} height={h * t} rx="1.6" /></svg>
}
const effort = (k: string, x: Partial<MenuItem> = {}): MenuItem => ({ id: k, label: aspectName(k), textValue: aspectName(k), description: ASPECTS[k]!.about, icon: <FramePicture k={k} />, ...x })

export function AspectPicker({ k, change }: { k: string; change: (k: string) => void }) {
  return (
    <Menu aria-label={$t`Frame`} align="start" items={Object.keys(ASPECTS).map((x) => effort(x, { kind: "radio", checked: x === k }))} onSelect={(i) => change(i.id)} trigger={
      <CellButton music={$t`Frame`} aria-label={$t`Frame: ${aspectName(k)}`}><span className="ck_"><FramePicture k={k} /><span>{aspectName(k)}</span><Icon n="textV" /></span></CellButton>} />
  )
}

export const otherAspectItem = (p: Pick<Video, "aspect">) => Object.keys(ASPECTS).filter((x) => x !== (p.aspect ?? "9x16")).map((x) => effort(x))
/** Rebuild the picture for another frame as a separate video, keeping the script and voice. */
export async function makeAspectCopy(p: Pick<Video, "id" | "aspect">, k: string) {
  try { const q = await call<Video>(`${p.id}/aspect`, { aspect: k }); if (q.id !== p.id) { go("v/" + q.id); notify($t`Building the ${aspectName(k)} version. The original is still there`) } } catch { /* the call already reported an error */ }
}
