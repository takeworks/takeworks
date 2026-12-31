// Agent models: the list comes from the agent's own tool, so a newly released model appears right away
import { useEffect, useState } from "react"
import { patch, call, send } from "./store"
import type { Settings, AgentModel } from "./types"
import { $t } from "./i18n"

export type Agent = Settings["agents"][number]
export const EFFORT_NAMES: Record<string, string> = { low: $t`Low`, medium: $t`Medium`, high: $t`High`, xhigh: $t`Extra high`, max: $t`Max` }
const remember = new Map<string, AgentModel[]>()

/** List of models for an agent, null means loading. lay: only ask when needed. */
export function useModel(id: string | undefined, take = true) {
  const [, draw] = useState(0)
  useEffect(() => {
    if (!id || !take) return
    let leftover = true, answered = false
    const done = (L: AgentModel[]) => { if (L.length || !remember.has(id)) remember.set(id, L); if (leftover) draw((n) => n + 1) }
    // the last list shows until the agent has answered, which can take seconds
    if (!remember.has(id)) send<AgentModel[]>(`model/${id}?last`).then((L) => { if (L.length && !answered) done(L) }, () => {})
    send<AgentModel[]>("model/" + id).then((L) => { answered = true; done(L) }, () => { answered = true; done([]) })
    return () => { leftover = false }
  }, [id, take])
  return (id && remember.get(id)) || null
}
export const findModel = (ds: AgentModel[] | null, i: string) => ds?.find((m) => m.id === i || m.real_name === i)
/** Change the model and thinking level. If the new model doesn't have the old level, let the app pick a level. */
export async function saveModel(a: Agent, ds: AgentModel[] | null, model: string, effort: string) {
  const m = findModel(ds, model || a.default_model)
  try { patch({ settings: await call<Settings>("settings", { models: { agent: a.id, model, effort: m && !m.effort.includes(effort) ? "" : effort } }) }); return true } catch { return false /* goi already reported */ }
}
export async function changeAgent(agent: string) { try { patch({ settings: await call<Settings>("settings", { agent }) }) } catch { /* goi already reported */ } }

/** The app's three tiers when using an API key. Cost is an estimate for a video of about one minute. */
export const PRESETS: Record<string, { name: string; about: string }> = {
  cheap: { name: $t`Saving`, about: $t`About $0.20 to $0.50 a video` },
  balanced: { name: $t`Balanced`, about: $t`About $0.40 to $1.30 a video` },
  best: { name: $t`Best`, about: $t`About $0.80 to $2.50 a video` },
}
