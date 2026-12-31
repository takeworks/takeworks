// Whether somebody works with an agent, and what this computer lacks for the way they work
import type { Settings } from "./types"

/** Until the settings are read, what was true the last time. Finding out takes a moment, and the screen should not change under the hand. */
export function hasAgent(c: Settings | null | undefined) {
  if (!c) return !localStorage.skNoAgent
  const has = c.agents.some((a) => a.installed && a.signed_in && !a.unchecked)
  if (!has && c.agents.some((a) => a.unchecked)) return !localStorage.skNoAgent
  if (has) delete localStorage.skNoAgent
  else localStorage.skNoAgent = "1"
  return has
}

/** Without an agent only what is needed to edit by hand counts. */
export const lacksTools = (c: Settings | null | undefined) => !!c && (hasAgent(c) ? !c.ready : c.checks.some((m) => m.id === "ffmpeg" && !m.installed))
