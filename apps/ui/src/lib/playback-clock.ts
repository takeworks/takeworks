// Playback clock: one audio file, one current second. Everything that runs on time (playhead, frames, numbers) registers here,
// so React doesn't have to redraw anything while playing at 60 frames/second.
import { useEffect, useLayoutEffect, useRef, useSyncExternalStore } from "react"
import { clamp } from "./format"
import { still } from "./motion"
import { notify } from "./store"
import { loudness, onPreview, preview } from "./preview"
import { $t } from "@/lib/i18n"

/** What the picture needs to know of a clock. */
export interface TimeSource { readonly t: number; readonly current: boolean; readonly a: { pause(): void }; subscribe: (f: () => void) => () => void; play: () => void }

export class PlayClock implements TimeSource {
  t = 0
  D = 1
  /** dragging the playhead: time follows the hand, not the audio */
  drag = false
  readonly a = new Audio()
  /** how it plays in Chat, where the buttons for it are. Studio plays as it is */
  chat = { speed: 1 }
  /** When the Mac app hides the window, the page stays alive, so the audio must be stopped manually */
  private readonly pause = () => this.a.pause()
  private transcribe = new Set<() => void>()
  private url = ""
  private raf = 0
  private waiting = false
  private readonly deaf: () => void
  constructor() {
    const hear = () => { this.a.volume = loudness(); this.a.muted = preview().muted }
    addEventListener("hide-window", this.pause)
    hear(); this.deaf = onPreview(hear)
    this.a.onplay = () => { cancelAnimationFrame(this.raf); this.ring(); this.notify() }
    this.a.onpause = this.a.onended = () => this.notify()
    this.a.onerror = () => { if (this.url) notify($t`Could not open the audio`) }
  }
  subscribe = (f: () => void) => (this.transcribe.add(f), () => void this.transcribe.delete(f))
  private notify() { this.transcribe.forEach((f) => f()) }
  private ring = () => {
    if (this.a.paused) return
    if (!this.drag) { this.t = Math.min(this.a.currentTime, this.D - 0.02); this.notify() }
    this.raf = requestAnimationFrame(this.ring)
  }
  get current() { return !this.a.paused }
  /** Change the audio file. If the address is the same, leave it alone, so changing the picture doesn't cut the audio. */
  nap(url: string, D: number) {
    this.D = D
    this.t = clamp(this.t, 0, D - 0.02)
    if (url !== this.url) { this.a.pause(); this.url = url; this.a.preload = "auto"; this.a.src = url; this.a.currentTime = this.t }
    this.notify()
  }
  mentions = (t: number) => {
    this.t = clamp(t, 0, this.D - 0.02)
    if (!this.waiting) {
      this.waiting = true
      const x = () => { this.waiting = false; if (this.url) this.a.currentTime = this.t }
      if (still()) x(); else requestAnimationFrame(x)
    }
    this.notify()
  }
  running = () => { this.a.currentTime = this.t; this.a.play().catch(() => {}) }
  play = () => { if (this.current) return this.a.pause(); if (this.t > this.D - 0.2) this.t = 0; this.running() }
  /** The view is gone. */
  close() { this.off(); this.deaf(); removeEventListener("hide-window", this.pause) }
  off() { this.url = ""; cancelAnimationFrame(this.raf); this.a.pause(); this.a.removeAttribute("src"); this.a.load() }
}
/** Call f whenever the time changes, and after every redraw. */
export function useTime(dh: TimeSource, f: () => void) {
  const r = useRef(f)
  useLayoutEffect(() => { r.current = f; f() })
  useLayoutEffect(() => dh.subscribe(() => r.current()), [dh]) // the clock goes on when a view leaves: its listener must be gone before the next view starts
}
/** A value derived from the time. Redraws only when the value changes. */
export const useTimeValue = <T extends number | boolean | string, C extends TimeSource>(dh: C, choices: (dh: C) => T) => useSyncExternalStore(dh.subscribe, () => choices(dh))

// Real waveform: decode the audio file once, keep the peak of each small interval
type Wave = { D: Float32Array; duration: number }
const remember = new Map<string, Promise<Wave>>()
export function waveform(u: string) {
  let x = remember.get(u)
  if (!x) {
    x = fetch(u).then((r) => (r.ok ? r.arrayBuffer() : Promise.reject())).then((b) => new OfflineAudioContext(1, 1, 22050).decodeAudioData(b)).then((a) => {
      const d = a.getChannelData(0), n = Math.ceil(a.duration * 50), k = d.length / n, D = new Float32Array(n)
      let m = 0
      for (let i = 0; i < n; i++) { let v = 0; for (let j = (i * k) | 0; j < (i + 1) * k && j < d.length; j++) { const y = Math.abs(d[j]); if (y > v) v = y } D[i] = v; if (v > m) m = v }
      return { D: D.map((v) => v / (m || 1)), duration: a.duration }
    })
    remember.set(u, x)
    x.catch(() => remember.delete(u))
  }
  return x
}
