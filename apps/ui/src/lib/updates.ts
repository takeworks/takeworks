// New versions of the app: the desktop side checks and downloads, this side shows it and asks for the restart
import { useEffect, useState } from "react"
import { notify, send } from "./store"

export interface UpdateStatus {
  stage: "idle" | "checking" | "up_to_date" | "downloading" | "ready" | "installing" | "failed"
  /** false when the app runs without its window, where nothing can be installed */
  available: boolean
  current: string; version?: string; notes?: string; percent?: number; error?: string
}
const MOVING = ["checking", "downloading", "installing"]

let now: UpdateStatus | null = null, timer = 0
const watching = new Set<(s: UpdateStatus | null) => void>()
const tell = (s: UpdateStatus | null) => { now = s; watching.forEach((f) => f(s)) }
/** Asks again soon while something is moving, else every five minutes. */
const look = async () => {
  clearTimeout(timer)
  const s = await send<UpdateStatus>("update").catch(() => null)
  if (s?.current) tell(s)
  if (watching.size) timer = window.setTimeout(look, s && MOVING.includes(s.stage) ? 700 : 300_000)
}
/** null: not known yet, or this server has no updates. */
export function useUpdate() {
  const [s, set] = useState(now)
  useEffect(() => { watching.add(set); if (watching.size === 1) void look(); else set(now); return () => { watching.delete(set); if (!watching.size) clearTimeout(timer) } }, [])
  return s
}
const act = async (action: "check" | "install" | "later") => {
  if (now && action !== "later") tell({ ...now, stage: action === "check" ? "checking" : "installing" })
  try { await send("update", { action }) } catch (e) { notify((e as Error).message) }
  void look()
}
export const checkForUpdate = () => void act("check")
export const installUpdate = () => void act("install")
/** Closes the window that asks. The button in the sidebar stays. */
export const postponeUpdate = () => void act("later")
