// Recording the screen. The recorder of the app asks what to record and shows the bar with Stop; here it is only started and watched
import { useEffect, useState } from "react"
import { call } from "./store"

export interface ScreenState {
  /** Whether this computer can do it */
  available: boolean; video?: string
  /** Missing: nothing is recorded */
  state?: "choosing" | "counting" | "recording" | "saving" | "failed" | /** It is on the timeline, but its sound is not as wished */ "kept"
  /** What went wrong: the screen or the microphone, the file, or a system that is too old */
  what?: "screen" | "voice" | "file" | "old" | "wrong" | "silent" | "missing"; /** The system did not allow it */ refused?: boolean; problem?: string
}
type Wish = { do: "start"; video: string; /** The picker of the system then offers only this */ kind: "window" | "screen"; sound: boolean; voice: boolean; index: number } | { do: "stop" | "forget" } | { do: "settings"; what?: string }

const NONE: ScreenState = { available: false }
/** Also sent when the server says that it changed (`store.ts`). */
const screenChanged = () => dispatchEvent(new Event("screen-changed"))
export const askScreen = (wish: Wish) => call<ScreenState>("screen", wish).then(screenChanged, () => {})

export function useScreen(): ScreenState {
  const [state, setState] = useState(NONE)
  useEffect(() => {
    let isHere = true
    const look = () => { if (!document.hidden) void fetch("/api/screen").then((r) => (r.ok ? r.json() as Promise<ScreenState> : NONE)).then((s) => isHere && setState(s), () => {}) }
    look()
    // the window is hidden while something is recorded, and hears nothing then
    addEventListener("screen-changed", look); document.addEventListener("visibilitychange", look)
    return () => { isHere = false; removeEventListener("screen-changed", look); document.removeEventListener("visibilitychange", look) }
  }, [])
  return state
}
