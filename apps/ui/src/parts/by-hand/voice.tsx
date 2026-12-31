// Clearer voice control in the Sound group: off by default, with light / normal / strong strengths.
import { SegmentedControl } from "@/components/ui/knowns/segmented-control"
import { set } from "@/lib/editor"
import { $t } from "@/lib/i18n"
import { isPageMusic, type ClearVoice, type Media, type Placed } from "@/lib/timeline"
import type { Video } from "@/lib/types"

export const CLEAR_VOICE_LEVELS = ["light", "normal", "strong"] as const

/** Clips with sound and the user's own audio recordings (not songs, page music, shipped effects, or drawn scenes). */
export const canClearVoice = (m: Media) =>
  m.sound && (m.kind === "video" || m.kind === "audio") && !isPageMusic(m) && !m.footage.startsWith("music:") && !m.footage.startsWith("sound:")

export const clearVoiceLabel = (v: ClearVoice) => (v === "light" ? $t`Light|voice` : v === "strong" ? $t`Strong` : $t`Normal`)

export function ClearVoiceControl({ L, p }: { L: Placed[]; p: Video }) {
  const levels = [...new Set(L.map((y) => y.clear_voice ?? "off"))]
  const on = L.some((y) => y.clear_voice && y.clear_voice !== "off")
  const one = levels.length === 1 && levels[0] !== "off" ? levels[0]! : undefined
  const ready = p.voice_clear?.ready ?? []
  const failed = p.voice_clear?.failed ?? []
  const music = p.voice_clear?.mostly_music ?? []
  const mostlyMusic = L.some((y) => music.includes(y.file.clip))
  const hasFailed = on && L.some((y) => y.clear_voice && y.clear_voice !== "off" && failed.includes(`${y.file.clip}:${y.clear_voice}`))
  const waiting = on && !hasFailed && !!p.voice_clear?.running && L.some((y) => y.clear_voice && y.clear_voice !== "off" && !ready.includes(`${y.file.clip}:${y.clear_voice}`))
  if (mostlyMusic && !on) return <p className="heHint">{$t`This clip is mostly music, so clearer voice is off.`}</p>
  return <>
    <label className="heMute"><input type="checkbox" checked={on} onChange={(e) => void set({ clear_voice: e.target.checked ? "normal" : "off" })} />{$t`Clearer voice`}</label>
    {mostlyMusic && <p className="heHint">{$t`This clip is mostly music — clearer voice may spoil it.`}</p>}
    {on && <SegmentedControl size="sm" className="heSpeeds" aria-label={$t`Clearer voice strength`} value={one ?? ""} onValueChange={(v) => void set({ clear_voice: v as ClearVoice })} options={CLEAR_VOICE_LEVELS.map((v) => ({ value: v, label: clearVoiceLabel(v) }))} />}
    {hasFailed && <p className="heHint" role="alert">{$t`Couldn’t make the voice clearer. Change a setting to try again.`}</p>}
    {waiting && <p className="heHint" role="status">{$t`Making the voice clearer…`}</p>}
  </>
}
