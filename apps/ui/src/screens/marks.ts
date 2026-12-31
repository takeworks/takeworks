// What the two bodies of a video share with the screen around them
import { useLayoutEffect, type RefObject } from "react"
import type { PlayClock } from "@/lib/playback-clock"
import type { Note, Video, ViewMode } from "@/lib/types"
import type { About } from "@/parts/conversation"

export type Marks = Record<string, string | undefined>
export interface Frame {
  p: Video; view: ViewMode; clock: PlayClock; root: RefObject<HTMLDivElement | null>; /** what the grid follows, as data attributes of the root */ marks: { current: Marks }
  /** the place in the conversation for a change that waits for a yes */ slot: HTMLElement | null
  /** where the playhead and the selected item are, asked when a message is sent */ time: { current: () => Pick<Note, "a" | "x" | "y" | "at"> }
  /** the agent is there, and floats over the picture */ connected: boolean; floating: boolean
  setAbout: (x: About | undefined) => void
}
export function putMarks(e: HTMLElement | null, marks: Marks) { if (e) for (const k in marks) if (marks[k] === undefined) delete e.dataset[k]; else e.dataset[k] = marks[k] }
/** The first time the root is not there yet: then the screen around does it, right after. */
export function useMarks({ root, marks }: Frame, own: Marks) {
  useLayoutEffect(() => { marks.current = own; putMarks(root.current, own) })
  useLayoutEffect(() => () => { const none = Object.fromEntries(Object.keys(marks.current).map((k) => [k, undefined])); putMarks(root.current, none) }, [])
}
