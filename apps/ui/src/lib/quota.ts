// The agent's plan quota and the video's context. If the server is old or the agent doesn't report it, leave empty and the interface hides itself.
import { useEffect, useState } from "react"
import { send } from "./store"
import { $t, LANG } from "./i18n"

export interface Frame { window: "5h" | "week"; group: string | null; /** percent used */ used: number; resets_at: number | string | null }
export interface Quota { plan: string | null; windows: Frame[] }
export interface ContextUse { agent: string; used: number; total: number }
const remember = new Map<string, Quota>()

const resetMoment = (at: Frame["resets_at"]) => (at === null ? NaN : typeof at === "number" ? at * 1000 : Date.parse(at))
/** What was left before a limit started over says nothing about now. */
const stillCounts = (k: Frame) => !(resetMoment(k.resets_at) <= Date.now())

const redraws = new Set<() => void>(), asking = new Map<string, Promise<void>>()
const keep = (agent: string, h: Quota) => { remember.set(agent, h); redraws.forEach((f) => f()) }
/** Several parts of a screen show the same agent. They share one question: the browser only allows six at a time, and an answer can take seconds. */
function ask(agent: string) {
  if (asking.has(agent)) return
  // what was left last time shows until the agent has answered
  if (!remember.has(agent)) send<Quota>(`quota/${agent}?last`).then((h) => {
    const windows = h.windows.filter(stillCounts)
    if (windows.length && !remember.has(agent)) keep(agent, { ...h, windows })
  }, () => {})
  asking.set(agent, send<Quota>("quota/" + agent).then((h) => { if (h?.windows) keep(agent, h) }, () => {}).finally(() => asking.delete(agent)))
}

/** when the beat changes, ask again. The server keeps the result for a minute, so asking often is fine. */
export function useQuota(agent: string | undefined, pace: unknown = 0): Quota | null {
  const [, draw] = useState(0)
  useEffect(() => { const f = () => draw((n) => n + 1); redraws.add(f); return () => void redraws.delete(f) }, [])
  useEffect(() => { if (agent) ask(agent) }, [agent, pace])
  return (agent && remember.get(agent)) || null
}
export function useContextUse(id: string | undefined, pace: unknown = 0): ContextUse | null {
  const [x, patch] = useState<{ id: string; n: ContextUse | null } | null>(null)
  useEffect(() => {
    if (!id) return
    let leftover = true
    send<ContextUse | null>(id + "/context").then((n) => { if (leftover) patch({ id, n: n?.total ? n : null }) }, () => {})
    return () => { leftover = false }
  }, [id, pace])
  return x && x.id === id ? x.n : null
}

/** Antigravity splits quota by model group: take only the group of the selected model. */
export const limitsOf = (h: Quota | null, model: string) => (h?.windows ?? []).filter((k) => !k.group || /gemini/i.test(k.group) === /gemini/i.test(model)).sort((a, b) => a.window.localeCompare(b.window)) // 5h comes before tuan
export const remaining = (k: Frame) => Math.max(0, Math.round(100 - k.used))
export const almostOut = (K: Frame[]) => K.filter((k) => remaining(k) < 20).sort((a, b) => remaining(a) - remaining(b))[0]
const story = LANG === "en" ? "en-US" : "vi-VN"
/** Today shows the time, further back shows the date. */
export function resetTime(at: Frame["resets_at"]) {
  const d = resetMoment(at)
  if (Number.isNaN(d)) return ""
  return new Intl.DateTimeFormat(story, d - Date.now() < 864e5 ? { hour: "numeric", minute: "2-digit" } : { day: "numeric", month: "short" }).format(d)
}
export const aspectName = (k: Frame) => (k.window === "5h" ? $t`5-hour limit` : $t`Weekly limit`)
