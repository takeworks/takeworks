// Words on the picture. The server draws them, for this window and for the finished file alike, so both show the same
import { useLayoutEffect, useRef, useState, useSyncExternalStore } from "react"
import { aspectOf } from "./aspect"
import type { Tone } from "./look"
import type { Text } from "./timeline"
import type { Video } from "./types"

export interface Choices { fonts: { font: string; name: string; file: string; weight: number | null }[]; styles: { style: string; text: Text }[]; captions: { look: string; text: Text; at_once: number; light: string | null }[]; /** colours that are ready */ filters: { filter: string; tone: Tone }[]; /** from one line to the next, for letters of size 1 */ line: number }
let choices: Choices | null = null, asked = false
const heard = new Set<() => void>()
/** The fonts and looks that can be chosen. Every font is also given to the window, to type with. */
async function ask() {
  asked = true
  try {
    const L: Choices = await (await fetch("/api/text-choices")).json()
    for (const f of L.fonts) document.fonts.add(new FontFace(`tw-${f.font}`, `url(/fonts/page/${f.file})`, f.weight ? { weight: "100 900" } : {}))
    choices = L
  } catch { asked = false }
  heard.forEach((f) => f())
}
export function useChoices(): Choices | null {
  if (!asked) void ask()
  return useSyncExternalStore((f) => (heard.add(f), () => void heard.delete(f)), () => choices)
}

/** The address of the picture of a text. It is another one whenever it looks different. */
export const pictureOf = (p: Video, t: Text) => `/p/${p.id}/text.png?${encodeURIComponent(JSON.stringify(t))}&${p.aspect ?? "9x16"}`

/** Pixels of the video for a letter size. */
export const scaleOf = (p: Video) => { const k = aspectOf(p); return Math.min(k.w, k.h) / 1080 }

/** The picture of a text and how large it is, for the letter size it was drawn with. The one before stays until the new one is there. */
export function usePicture(p: Video, t: Text | undefined) {
  const url = t && pictureOf(p, t), [pic, setPic] = useState<{ url: string; w: number; h: number; size: number } | null>(null), last = useRef(url)
  useLayoutEffect(() => {
    last.current = url
    if (!t || !url) return setPic(null)
    const i = new Image(), size = t.size
    i.onload = () => { if (last.current === url) setPic({ url, w: i.naturalWidth, h: i.naturalHeight, size }) }
    i.src = url
  }, [url])
  return pic
}

/** Where a picture starts whose middle is at a place of the frame. Always an even pixel, as in the finished file. */
export const cornerOf = (place: number, side: number, size: number) => Math.round((place * side - size / 2) / 2) * 2

/** The same for one that is moved, where places between two pixels count. */
export const edgeOf = (place: number, side: number, size: number) => place * side - size / 2

const missing = new Map<string, Promise<string>>()
/** The characters no font has. */
export function missingIn(url: string): Promise<string> {
  let x = missing.get(url)
  if (!x) {
    if (missing.size > 200) missing.clear()
    missing.set(url, (x = fetch(url).then((r) => decodeURIComponent(r.headers.get("x-missing") ?? "")).catch(() => "")))
  }
  return x
}
