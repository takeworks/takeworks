// Snapshot of the data the player and timeline are using. Only replaced when the picture or audio really changes.
import { useState } from "react"
import { hash } from "./format"
import type { Scene, Sentence, SceneMark, SoundEffect, Video } from "./types"

export interface Cut { lock: string; id: string; installed: boolean; version: number; D: number; scenes: Scene[]; sentence: Sentence[]; audio: string; animate: SoundEffect[] }
export const hasVisuals = (p: Video) => !!p.scenes && (p.version ?? 0) > 0
/** The sound of the page as it was drawn. */
export const pageSound = (p: Video) => `/p/${p.id}/listen.m4a?${p.duration}-${hash(JSON.stringify([p.sentences ?? [], p.sound_code]))}`
export const matches = (k: SceneMark | undefined, c: SceneMark) => !!k && k.name === c.name && Math.abs(k.a - c.a) < 0.06

function snapshot(p: Video, old: Cut | null): Cut | null {
  // while the voice is being re-recorded, keep the old timeline until the new voice arrives
  if (old && p.current === "voice") return old
  const installed = hasVisuals(p)
  const sentences = p.sentences ?? []
  if (!p.duration || (!installed && !sentences.length) || !(old || installed || p.steps.voice?.st === "done")) return old && p.running ? old : null
  const D = p.duration, C = installed ? p.scenes! : []
  const lock = JSON.stringify([installed, installed && p.version, D, C.map((c) => [c.name, c.a, c.picture]), sentences.map((c) => [c.text, c.start]), p.sound_code])
  if (old?.lock === lock) return old
  return { lock, id: p.id, installed, version: p.version ?? 0, D, scenes: C.map((c, i) => ({ ...c, b: C[i + 1]?.a ?? D })), sentence: sentences, animate: p.sound_effects ?? [], audio: pageSound(p) }
}
/** holdBack: in the middle of typing a Vietnamese word in the sentence edit box, wait until that word is finished. */
export function useCut(p: Video, holdBack: boolean) {
  const [cutNow, patch] = useState(() => snapshot(p, null)), fresh = holdBack ? cutNow : snapshot(p, cutNow)
  if (fresh !== cutNow) patch(fresh)
  return fresh
}
