// Text the agent is writing. Text arrives in chunks so it is released gradually to look even: when a lot is waiting, release faster, never lag more than half a second.
import { useEffect, useState, useSyncExternalStore } from "react"

type Wave = { wording: string; writing: boolean }
const EMPTY: Wave = { wording: "", writing: false }
export class StreamingText {
  private s = EMPTY
  private transcribe = new Set<() => void>()
  subscribe = (f: () => void) => (this.transcribe.add(f), () => void this.transcribe.delete(f))
  read = () => this.s
  open(id: string) {
    let t = "", out = 0, ended = true, hidden = false
    const e = new EventSource(`/api/${id}/live`)
    e.onmessage = (m) => {
      const x = JSON.parse(m.data) as { n: number; type?: string; text?: string; add?: string; ended?: boolean }
      if (x.type) hidden = x.type === "script"
      if (!x.n || hidden) { t = ""; out = 0; ended = true } else { if (x.add === undefined) { t = x.text ?? ""; out = 0 } else t += x.add; ended = !!x.ended }
    }
    const h = setInterval(() => {
      if (out < t.length) out = Math.min(t.length, out + Math.max(2, Math.ceil((t.length - out) / 9)))
      const wording = t.slice(0, out), writing = !!t && (!ended || out < t.length)
      if (wording !== this.s.wording || writing !== this.s.writing) { this.s = { wording, writing }; this.transcribe.forEach((f) => f()) }
    }, 45)
    return () => { e.close(); clearInterval(h) }
  }
}
export function useStreamingText(id: string) { const [c] = useState(() => new StreamingText()); useEffect(() => c.open(id), [id]); return c }
export const useWave = (c: StreamingText) => useSyncExternalStore(c.subscribe, c.read)
