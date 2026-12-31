// The note being written in this view of a video. Going to the other view or to another video hides it, and coming back shows it again with its words
import { useLayoutEffect, useReducer } from "react"
import { flushSync } from "react-dom"
import { aspectOf } from "@/lib/aspect"
import { dropEmpty, openNotes } from "@/lib/notes"
import type { Note } from "@/lib/types"
import type { Frame } from "@/screens/marks"
import { NoteBox } from "./note-box"
import { besideArea } from "./pick-frame"

export function useNote({ p, view }: Pick<Frame, "p" | "view">, added: (n: Note) => void) {
  const key = `${p.id} ${view}`, [, show] = useReducer((n: number) => n + 1, 0), note = openNotes.get(key)
  useLayoutEffect(() => {
    // the picture has another place now than when it was left
    const o = openNotes.get(key), r = document.querySelector("#preview-panel :is(.heFrame,.phone)")?.getBoundingClientRect()
    if (o && o.n.x != null && r?.width) { [o.x, o.y] = besideArea(r, r.width / aspectOf(p).w, o.n.x, o.n.y!, o.n.w, o.n.h); show() }
    return () => dropEmpty(key)
  }, [key])
  const ask = (x: number, y: number, n: Note) => {
    const words = note && !note.ended ? note.n.text : "" // pointing at another place takes the words along
    openNotes.delete(key); flushSync(show)
    openNotes.set(key, { k: Date.now(), x, y, n: { ...n, text: words || n.text, view } }); show()
  }
  const done = (add: boolean) => { if (openNotes.get(key) !== note) return; openNotes.delete(key); show(); if (add) added(note!.n) }
  return { asking: note?.n, ask, box: note && <NoteBox key={note.k} x={note.x} y={note.y} n={note.n} typed={(text) => { note.n.text = text }} ended={() => { note.ended = true }} done={done} /> }
}
