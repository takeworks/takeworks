// The voices to choose from, and playing a sample of one at a time
import { useEffect, useRef, useState } from "react"
import { notify, call, patch, send } from "./store"
import type { EnglishVoice, Settings } from "./types"
import { $t } from "./i18n"

export function useVoices() {
  const [voices, setVoices] = useState<EnglishVoice[] | null>(null), [error, setError] = useState("")
  const load = () => { setError(""); send<EnglishVoice[]>("voice").then(setVoices, (e: Error) => setError(e.message)) }
  useEffect(load, [])
  return { voices, error, load }
}

/** Voices made for English. The account may hold voices of other languages, which read English with a strong accent. */
export const englishOnly = (L: EnglishVoice[]) => L.filter((v) => !v.other)

export const chooseVoice = (id: string) => call<Settings>("settings", { english_voice: id }).then((settings) => patch({ settings }), () => {})

/** Plays one sample at a time. `part` runs from 0 to 1 while it plays. */
export function useSample() {
  const [playing, setPlaying] = useState(""), [part, setPart] = useState(0), audio = useRef<HTMLAudioElement | null>(null)
  const stop = () => { audio.current?.pause(); audio.current = null; setPlaying(""); setPart(0) }
  useEffect(() => {
    if (!playing) return
    let frame = 0
    const tick = () => { const a = audio.current; if (a?.duration) setPart(a.currentTime / a.duration); frame = requestAnimationFrame(tick) }
    tick()
    return () => cancelAnimationFrame(frame)
  }, [playing])
  useEffect(() => { addEventListener("hide-window", stop); return () => { removeEventListener("hide-window", stop); audio.current?.pause() } }, [])
  const toggle = (v: Pick<EnglishVoice, "id" | "preview">) => {
    const same = playing === v.id
    stop()
    if (same || !v.preview) return
    const a = (audio.current = new Audio(v.preview)), end = () => { if (audio.current === a) stop() }
    a.onended = end
    a.onerror = () => { end(); notify($t`Could not play the preview`) }
    setPlaying(v.id)
    a.play().catch(() => {})
  }
  return { playing, part, toggle, stop }
}

/** A steady drawing for each voice, so a card is easy to find again. It is a picture, not a measurement. */
export function voiceBars(id: string, count: number) {
  let seed = [...id].reduce((a, c) => (a * 31 + c.charCodeAt(0)) >>> 0, 7)
  return Array.from({ length: count }, (_, i) => {
    seed = (seed * 1103515245 + 12345) >>> 0
    return Math.round(24 + 76 * (0.35 + 0.65 * Math.abs(Math.sin(i * 0.55 + (seed % 7) / 4))) * (0.55 + ((seed >> 8) % 100) / 220))
  }).map((x) => Math.min(100, x))
}
