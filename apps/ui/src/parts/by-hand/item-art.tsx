// What an item looks like on the timeline: pictures of the film along it, and how loud it is. Only the part in view is drawn.
import { useEffect, useRef, useState, useSyncExternalStore } from "react"
import type { Drawn } from "@/lib/page"
import { FPS, moving, type Placed } from "@/lib/timeline"

interface Strip { step: number; tiles: number; row: number; rate: number; peaks: number[]; loudest?: number }
const strips = new Map<string, Promise<Strip>>(), pictures = new Map<string, Promise<HTMLImageElement>>()
/** Read once. A file that is not there yet is asked for again next time. */
const once = <T,>(all: Map<string, Promise<T>>, url: string, read: () => Promise<T>) => {
  let x = all.get(url)
  if (!x) { x = read(); all.set(url, x); x.catch(() => all.delete(url)) }
  return x
}
export const strip = (url: string) => once(strips, url, () => fetch(url).then((r) => (r.ok ? (r.json() as Promise<Strip>) : Promise.reject(Error(url)))))
const picture = (url: string) => once(pictures, url, () => new Promise<HTMLImageElement>((ok, no) => { const i = new Image(); i.onload = () => ok(i); i.onerror = no; i.src = url }))

/** The colours are painted, so they are painted again when the theme changes. */
const watchTheme = (f: () => void) => { const o = new MutationObserver(f); o.observe(document.documentElement, { attributeFilter: ["class"] }); return () => o.disconnect() }
const useDark = () => useSyncExternalStore(watchTheme, () => document.documentElement.classList.contains("dark"))

/** `zoom`: pixels for each picture. `from`, `to`: the pixels of the item that can be seen. */
export function ItemArt({ video, x, drawn, sound, zoom, height, from, to }: { video: string; x: Placed; /** for a scene an agent drew */ drawn?: Drawn; /** changes with the sound of the page */ sound?: string; zoom: number; height: number; from: number; to: number }) {
  const canvas = useRef<HTMLCanvasElement>(null), dark = useDark(), [data, setData] = useState<{ strip?: Strip; tiles?: HTMLImageElement }>({}), m = x.file, base = `/p/${video}/web/clips/${m.clip}`
  // the loudness is there before the pictures are, so it is asked for again when more is ready
  const stage = m.copy === "ready" ? 2 : m.progress > 0 ? 1 : 0
  useEffect(() => {
    let off = false
    const keep = (d: typeof data) => { if (!off) setData((old) => ({ ...old, ...d })) }
    if (m.kind === "scene") {
      if (drawn?.sound) void strip(drawn.sound).then((s) => keep({ strip: s }), () => {})
      if (drawn?.picture) void picture(drawn.picture).then((tiles) => keep({ tiles }), () => {})
    } else if (stage === 2) {
      if (m.kind !== "image") void strip(`${base}.json${m.footage === "page:music" ? `?${sound ?? ""}` : ""}`).then((s) => keep({ strip: s }), () => {})
      if (m.kind !== "audio") void picture(m.kind === "image" ? `${base}.jpg` : `${base}-strip.jpg`).then((tiles) => keep({ tiles }), () => {})
    } else if (m.kind !== "audio" && m.footage) void picture(`/footage/${m.footage}/thumb`).then((tiles) => keep({ tiles }), () => {})
    return () => { off = true }
  }, [stage, base, drawn?.picture, drawn?.sound, sound])
  const width = Math.max(1, Math.round(to - from)), films = m.kind !== "audio", first = m.first ?? 0, talks = moving(x), speed = x.speed ?? 1, wave = m.sound ? (films ? 16 : height) : 0, top = films ? height - wave : 0
  useEffect(() => {
    const c = canvas.current!, k = devicePixelRatio || 1, g = c.getContext("2d")!
    c.width = Math.round(width * k); c.height = Math.round(height * k)
    g.scale(k, k)
    const { strip: s, tiles } = data, style = getComputedStyle(c)
    if (films && tiles) {
      const many = !!s && s.tiles > 0 && m.copy === "ready" && m.kind === "video"
      const lines = many ? Math.ceil(s.tiles / s.row) : 1, w = many ? tiles.naturalWidth / s.row : tiles.naturalWidth, h = tiles.naturalHeight / lines
      const wide = Math.max(8, (top * w) / h)
      for (let i = Math.floor(from / wide); i * wide < to; i++) {
        const second = ((x.from + ((i + 0.5) * wide) / zoom) * speed) / FPS, n = many ? Math.max(0, Math.min(s.tiles - 1, Math.floor(second / s.step))) : 0
        g.drawImage(tiles, (n % (s?.row || 1)) * w, Math.floor(n / (s?.row || 1)) * h, w, h, i * wide - from, 0, wide, top)
      }
    }
    if (wave && s?.peaks.length) {
      g.fillStyle = style.getPropertyValue("--he-wave").trim() || style.color
      g.globalAlpha = x.muted || !x.volume ? 0.25 : 1
      const loudest = Math.max(12, s.loudest ??= s.peaks.reduce((n, v) => Math.max(n, v), 0)) // a quiet file still shows its shape
      const middle = films ? height : height / 2, most = films ? wave - 3 : height / 2 - 4
      for (let px = 0; px < width; px += 3) {
        const at = (from + px) / zoom, a = Math.floor(((first + (x.from + at) * speed) / FPS) * s.rate), b = Math.max(a + 1, Math.floor(((first + (x.from + at + 3 / zoom) * speed) / FPS) * s.rate))
        if (at >= talks) break // a picture that is held makes no sound
        let v = 0
        for (let j = a; j < b && j < s.peaks.length; j++) v = Math.max(v, s.peaks[j]!)
        const fade = Math.min(1, x.fade_in ? at / x.fade_in : 1, x.fade_out ? (x.length - at) / x.fade_out : 1)
        const tall = Math.max(1, Math.min(most, (v / loudest) * (x.muted ? 1 : x.volume) * Math.max(0, fade) * most))
        g.fillRect(px, films ? middle - tall : middle - tall, 2, films ? tall : tall * 2)
      }
    }
  }, [data, dark, width, from, height, zoom, first, talks, speed, x.from, x.length, x.volume, x.muted, x.fade_in, x.fade_out])
  return <canvas className="heArt" ref={canvas} style={{ left: from, width, height }} aria-hidden="true" />
}
