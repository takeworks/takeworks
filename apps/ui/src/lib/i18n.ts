// Interface language. The code holds the English: $t`Delete ${n} scene(s)` looks up its Vietnamese in vi.ts.
// Read once when the page opens; if changed in Settings, reload the page.
import { VOICES, SERVER_TEXT } from "./en"
import { FROM_ENGLISH, UI } from "./vi"

export type Lang = "en" | "vi"
export const LANG: Lang = localStorage.skLang === "vi" ? "vi" : "en", EN = LANG === "en"
export const setLang = (n: Lang) => { localStorage.skLang = n; location.reload() }

/** Fill the changed parts into the sentence. "(s)" follows the nearest number before it. */
const filling = (templates: string, X: string[]) => {
  let number = ""
  return templates.replace(/\{(\d)\}|\(s\)/g, (m, i) => { if (m === "(s)") return number === "1" ? "" : "s"; const x = X[+i] ?? ""; if (/^\d+$/.test(x)) number = x; return x })
}
export function $t(p: TemplateStringsArray, ...x: unknown[]): string {
  const X = x.map((v) => String(v ?? "")), k = p.reduce((a, s, i) => `${a}{${i - 1}}${s}`)
  // a text may have been written among the messages of the server
  const vietnamese = EN ? undefined : UI[k] ?? FROM_ENGLISH[k]
  if (!EN && vietnamese === undefined && import.meta.env.DEV) console.warn("not translated:", k)
  // a note after "|" only tells two meanings apart
  return filling(vietnamese || k.replace(/\|[^|{}]+$/, ""), X)
}

const name = (s: string) => s.replace(/[.*+?^$()|[\]\\]/g, "\\$&")
// templates with a lot of fixed text are tried first, so "{0}. Details in {1}" doesn't swallow other sentences
type Table = { exact: Record<string, string>; patterns: (readonly [RegExp, string])[] }
/** Longest sentence first, so a short one never takes the place of a more exact one. */
const table = (exact: Record<string, string>): Table => ({
  exact,
  patterns: Object.entries(exact).filter(([k]) => k.includes("{0}")).sort((a, b) => b[0].replace(/\{\d\}/g, "").length - a[0].replace(/\{\d\}/g, "").length)
    .map(([k, v]) => [new RegExp(`^${name(k).replace(/\{\d\}/g, "([\\s\\S]+?)")}$`), v] as const),
})
/** Every sentence the other way round. The changed parts are counted in the order they appear, "(s)" is a plural that may be there. */
const inverse = (sentences: Record<string, string>) => {
  const all: Record<string, string> = {}
  for (const [vietnamese, english] of Object.entries(sentences)) {
    const order = [...english.matchAll(/\{(\d)\}/g)].map((m) => m[1])
    let i = 0
    const k = english.replace(/\{\d\}/g, () => `{${i++}}`), v = vietnamese.replace(/\{(\d)\}/g, (_, n) => `{${order.indexOf(n)}}`)
    for (const x of k.includes("(s)") ? [k.replaceAll("(s)", ""), k.replaceAll("(s)", "s")] : [k]) all[x] ??= v
  }
  return all
}
const TO_ENGLISH = table(SERVER_TEXT), TO_VIETNAMESE = table({ ...inverse(SERVER_TEXT), ...FROM_ENGLISH })
const swap = (t: Table, s: string): string => {
  if (!s || t.exact[s]) return t.exact[s] ?? s
  for (const [r, v] of t.patterns) { const m = r.exec(s); if (m) return filling(v, m.slice(1).map((x) => swap(t, x))) }
  return s
}
/** Sentences the server sends out. If not in the table (agent speech, scene names), keep as is. */
export const translate = (s: string, always = false): string => swap(EN || always ? TO_ENGLISH : TO_VIETNAMESE, s)
/** "nam, trung niên, giọng miền Bắc" */
export const voiceNote = (s: string) => (EN ? s.split(", ").map((x) => VOICES[x] ?? x.replace(/^giọng (.+)$/, "$1 accent")).join(", ") : s)
/** Decimal number: 1.5 or 1,5 */
export const decimals = (n: number, margin = 1) => (EN ? n.toFixed(margin) : n.toFixed(margin).replace(".", ","))
