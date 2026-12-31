/** Colours as hue (0-360), saturation and brightness (0-1), which is how a person picks them. */
export type Hsv = { h: number; s: number; v: number }

/** "#abc", "abc" or "#aabbcc" as #AABBCC. Anything else is undefined. */
export function toHex(text: string): string | undefined {
  const t = text.trim().replace(/^#/, "")
  if (/^[0-9a-f]{3}$/i.test(t)) return `#${[...t].map((c) => c + c).join("")}`.toUpperCase()
  return /^[0-9a-f]{6}$/i.test(t) ? `#${t}`.toUpperCase() : undefined
}

export function hsvToHex({ h, s, v }: Hsv): string {
  const part = (n: number) => {
    const k = (n + h / 60) % 6
    return Math.round(255 * v * (1 - s * Math.max(0, Math.min(k, 4 - k, 1)))).toString(16).padStart(2, "0")
  }
  return `#${part(5)}${part(3)}${part(1)}`.toUpperCase()
}

/** Grey has no hue and black no saturation either, so `before` keeps the handles where they were. */
export function hexToHsv(hex: string, before?: Hsv): Hsv {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255) as [number, number, number]
  const v = Math.max(r, g, b), range = v - Math.min(r, g, b)
  if (!v) return { h: before?.h ?? 0, s: before?.s ?? 0, v }
  if (!range) return { h: before?.h ?? 0, s: 0, v }
  const h = v === r ? (g - b) / range : v === g ? 2 + (b - r) / range : 4 + (r - g) / range
  return { h: (h * 60 + 360) % 360, s: range / v, v }
}
