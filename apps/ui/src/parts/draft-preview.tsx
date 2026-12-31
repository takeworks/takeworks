// Preview a segment that just got HTML right away: loop exactly that segment, from the version the agent is still writing.
// The new version loads in the background before replacing the old one, and playback time follows the shared clock, so swapping versions does not jump back to the start.
import { useEffect, useRef, useState } from "react"
import { still } from "@/lib/motion"

export interface Range { i: number; name: string; a: number; d: number }
type K = { u: string; i: number; shown: boolean; at: number }
const BEAT = 8000

export function DraftPreview({ passage, src, kh, wording }: { passage: Range; /** path to the latest version */ src: string; kh: { w: number; h: number }; wording: React.ReactNode }) {
  const [F, setF] = useState<K[]>([]), o = useRef<HTMLDivElement>(null), m = useRef({ passage, src, F })
  Object.assign(m.current, { passage, src, F })
  useEffect(() => {
    const review = () => {
      const { F, src, passage } = m.current, last = F.at(-1), price = last ? Date.now() - last.at : 1e9
      if (!src || last?.u === src || (last && price < (last.i === passage.i ? BEAT : last.shown ? 0 : 3000))) return
      setF((F) => [...F.filter((k) => k.shown), { u: src, i: passage.i, shown: false, at: Date.now() }])
    }
    review()
    const h = setInterval(review, 1000)
    return () => clearInterval(h)
  }, [src, passage.i])
  const aspect = () => [...(o.current?.querySelectorAll("iframe") ?? [])]
  const send = () => {
    const { a, d } = m.current.passage, t = a + (still() ? d * 0.6 : (performance.now() / 1000) % Math.max(0.5, d))
    aspect().forEach((f) => f.contentWindow?.postMessage({ t }, "*"))
  }
  useEffect(send, [passage.i])
  useEffect(() => {
    const transcribe = (e: MessageEvent) => {
      if (!e.data?.ready) return
      send()
      const u = aspect().find((f) => f.contentWindow === e.source)?.getAttribute("src")
      if (u) setTimeout(() => setF((F) => { const i = F.findIndex((k) => k.u === u); return i < 0 ? F : F.slice(i).map((k, j) => (j ? k : { ...k, shown: true })) }), 80)
    }
    let r = 0
    const running = () => { send(); r = requestAnimationFrame(running) }
    r = requestAnimationFrame(running)
    addEventListener("message", transcribe)
    const b = o.current!, clear = new ResizeObserver(() => b.style.setProperty("--fit", String(b.clientWidth / kh.w)))
    clear.observe(b)
    return () => { cancelAnimationFrame(r); removeEventListener("message", transcribe); clear.disconnect() }
  }, [kh.w])
  return <figure className="xd_">
    <div ref={o} style={{ aspectRatio: `${kh.w} / ${kh.h}`, width: `min(100%, 46dvh * ${kh.w / kh.h})` }}>{F.map((k) => <iframe key={k.u} src={k.u} sandbox="allow-scripts" title={passage.name} tabIndex={-1} className={k.shown ? "shown" : ""} style={{ width: kh.w, height: kh.h }} />)}</div>
    <figcaption>{wording}</figcaption>
  </figure>
}
