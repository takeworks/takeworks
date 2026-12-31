import { translate, EN, decimals } from "./i18n"

export const mmss = (t: number) => `${Math.floor(t / 60)}:${String(Math.floor(t % 60)).padStart(2, "0")}`
/** 0:41.467, the way the timeline writes it. */
export const precise = (t: number) => { const n = Math.max(0, Math.round(t * 1000)); return `${Math.floor(n / 60000)}:${String(Math.floor(n / 1000) % 60).padStart(2, "0")}.${String(n % 1000).padStart(3, "0")}` }
/** Seconds from what somebody typed: 41.467, 0:41.467 or 41,467. Null when it is no time. */
export const readTime = (s: string) => { const m = /^(?:(?:(\d+):)?(\d+):)?(\d+(?:[.,]\d*)?|[.,]\d+)$/.exec(s.trim()); return m ? (Number(m[1] ?? 0) * 60 + Number(m[2] ?? 0)) * 60 + parseFloat(m[3]!.replace(",", ".")) : null }
export const clock = (t: number) => mmss(Math.max(0, t))
export const decimal = decimals
/** Text from the server, converted to the current language. */
export const serverText = (s: unknown) => EN ? translate(String(s ?? "")) : translate(String(s ?? "")).replace(/lời kể/gi, (m) => (m[0] === "L" ? "Lời đọc" : "lời đọc"))
/** A chat message from the app: in the language the person writes in, whatever language the buttons use. */
export const messageText = (m: { text: string; lang?: string }) => (m.lang === "vi" ? m.text : m.lang === "en" ? translate(m.text, true) : serverText(m.text))
export const plain = (s: string) => s.toLowerCase().normalize("NFD").replace(/[\u0300-\u036f]/g, "").replace(/đ/g, "d")
export const domain = (u: string) => { try { return new URL(u).hostname.replace(/^www\./, "") } catch { return u } }
export const clamp = (x: number, a: number, b: number) => Math.max(a, Math.min(b, x))
export const hash = (s: string) => { let h = 0; for (let i = 0; i < s.length; i++) h = (h * 31 + s.charCodeAt(i)) | 0; return (h >>> 0).toString(36) }
