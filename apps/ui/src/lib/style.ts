// Channel style: who the videos talk to, plus the lines the agent always remembers. One per project, and one shared by every video.
import { notify, patch, read, send, useStore } from "./store"
import type { Project, SharedStyle, StyleLine } from "./types"

/** The id used for the style every video shares. */
export const SHARED = "*"
type Patch = Partial<Pick<Project, "who" | "rules" | "off" | "template" | "music" | "eleven_voice" | "english_voice">>

const put = (id: string, x: Patch) => (id === SHARED ? patch({ shared: { ...read().shared, ...x } as SharedStyle }) : patch({ projectList: read().projectList.map((d) => (d.id === id ? { ...d, ...x } : d)) }))

/** Shows the change at once, then saves. A failed save puts the old value back. */
export async function saveStyle(id: string, x: Patch) {
  const old = id === SHARED ? read().shared : read().projectList.find((d) => d.id === id)
  if (!old) return false
  put(id, x)
  try {
    if (id === SHARED) patch({ shared: await send<SharedStyle>("style", x) })
    else patch({ projectList: (await send<{ ds: Project[] }>("projects", { id, ...x })).ds })
    return true
  } catch (e) { put(id, Object.fromEntries(Object.keys(x).map((k) => [k, (old as unknown as Record<string, unknown>)[k]]))); notify((e as Error).message); return false }
}
export const newLine = (t: string): StyleLine => ({ id: `r${Date.now()}${Math.random().toString(36).slice(2, 6)}`, t })

/** Lines a new video in this project follows: its own, then the shared ones it has not turned off. */
export function useLines(d?: Project) {
  const shared = useStore((s) => s.shared)
  return { own: d?.rules ?? [], shared: shared.rules.filter((r) => !d?.off?.includes(r.id)), off: shared.rules.filter((r) => d?.off?.includes(r.id)), who: d?.who || shared.who }
}
