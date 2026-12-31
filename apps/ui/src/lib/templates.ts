import type { Template } from "./types"
import { $t, EN } from "@/lib/i18n"
export const templateType = (m: Template) => (m.story && m.look ? $t`Story and style` : m.story ? $t`Story` : m.look ? $t`Style` : m.captions ? $t`Captions` : $t`Rule`)
/** Built-in templates carry an English version; user templates are kept as is. */
export const shownTemplates = (L: Template[]) => (EN ? L.map((m) => (m.en ? { ...m, ...m.en } : m)) : L)
export const templateName = (L: Template[]) => L.flatMap((m) => [m.name, m.slug])
const fence = (T: string[]) => [...T].filter(Boolean).sort((a, b) => b.length - a.length).map((t) => t.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|")
/** Match #Template name and @Video name in the sentence, longer names first. */
export const templateRx = (T: string[], V: string[] = []) => {
  const L = [T.length && `#(?:${fence(T)})`, V.length && `@(?:${fence(V)})`].filter(Boolean)
  return L.length ? new RegExp(`(?<!\\S)(?:${L.join("|")})(?![\\p{L}\\p{N}-])`, "giu") : null
}
