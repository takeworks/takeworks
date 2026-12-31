import { serverText } from "./format"
import type { Video } from "./types"
import { $t } from "./i18n"
/** What the agent is doing right now, in one sentence. null if not running. */
export function currentJob(p: Video): { name: string; started?: number } | null {
  if (!p.running) return null
  const b = p.editing ?? (p.current ? p.steps[p.current] : null), v = b?.jobs?.at(-1)
  return { name: v ? serverText(v[0]) : $t`Agent working`, started: b?.started }
}
