// Aspect ratios. The short side is always 1080. When adding a new ratio, also add it to `crates/takeworks-video/src/frame.rs`
import type { CSSProperties } from "react"
import { $t } from "./i18n"

export const ASPECTS: Record<string, { w: number; h: number; about: string }> = {
  "9x16": { w: 1080, h: 1920, about: $t`TikTok, Reels, Shorts` },
  "16x9": { w: 1920, h: 1080, about: $t`YouTube, desktop, TV` },
  "9x18": { w: 1080, h: 2160, about: $t`Tall phone screen` },
  "18x9": { w: 2160, h: 1080, about: $t`Wide phone screen` },
  "1x1": { w: 1080, h: 1080, about: $t`Square post` },
  "4x5": { w: 1080, h: 1350, about: $t`Instagram post` },
  "3x4": { w: 1080, h: 1440, about: $t`Portrait, shorter than TikTok` },
  "4x3": { w: 1440, h: 1080, about: $t`Landscape, nearly square` },
}
export const aspectOf = (p?: { aspect?: string } | null) => ASPECTS[p?.aspect ?? ""] ?? ASPECTS["9x16"]!
export const aspectName = (k?: string) => (k && ASPECTS[k] ? k : "9x16").replace("x", ":")
export const hasText = (p?: { aspect?: string } | null) => { const k = aspectOf(p); return `${k.w} × ${k.h}` }
/** CSS variables: --ti is the width to height ratio, --kw --kh are the real size. */
export const aspectStyle = (p?: { aspect?: string } | null) => { const k = aspectOf(p); return { "--ti": +(k.w / k.h).toFixed(5), "--kw": `${k.w}px`, "--kh": `${k.h}px` } as CSSProperties }
