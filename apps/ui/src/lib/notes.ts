// Notes belong to the video and to the view, Chat or Studio, they were made in. What somebody wrote waits there until they are back
import type { Note, ViewMode } from "./types"

/** A note that is being written, and where its box opened. */
export interface OpenNote { k: number; x: number; y: number; n: Note; /** added or given up: it only fades out */ ended?: boolean }
const kept = new Map<string, Note[]>(), open = new Map<string, OpenNote>()

/** Leaving one video for another: its notes stay with it. */
export function turnTo(from: string | null, notes: Note[], to: string | null): Note[] {
  if (from) { if (notes.length) kept.set(from, notes); else kept.delete(from) }
  return (to && kept.get(to)) || []
}
/** Changes the notes of a video that is not open. */
export const changeKept = (id: string, f: (L: Note[]) => Note[]) => void kept.set(id, f(kept.get(id) ?? []))
export const isOf = (n: Note, view: ViewMode) => !n.view || n.view === view
export const openNotes = open
/** One without a word is not worth keeping. */
export function dropEmpty(key: string) { const o = open.get(key); if (o && (o.ended || !o.n.text.trim())) open.delete(key) }
