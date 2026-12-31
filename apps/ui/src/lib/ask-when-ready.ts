// The first request about the user's own clips. The agent looks at pictures of them, so it waits until they are prepared
import { send, workOn } from "./store"
import type { Video } from "./types"
import { giveBack } from "./unsent"

const LONGEST = 15 * 60_000, wait = (ms: number) => new Promise((r) => setTimeout(r, ms))

/** Sends `message` once every clip of the video is ready. When that does not work out, its words wait in the box of that video. */
export async function askWhenReady(id: string, message: Record<string, unknown>) {
  const until = Date.now() + LONGEST
  let ready = false
  while (!ready && Date.now() < until) {
    const p = await send<Video>(id).catch(() => null)
    ready = !!p && !!p.timeline?.media.length && p.timeline.media.every((m) => m.copy !== "running")
    if (!ready) await wait(1500)
  }
  if (!ready || !(await workOn(id, "message", message))) giveBack(id, { text: String(message.text ?? "") })
}
