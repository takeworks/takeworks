// A small box to write down what should change at one place of the picture
import { useLayoutEffect, useRef, useState, type FormEvent } from "react"
import { createPortal } from "react-dom"
import { animate, leave } from "@/lib/motion"
import { patch, read } from "@/lib/store"
import type { Note } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { NoteTime } from "./common"

let noteCount = 0

/** The note box pops up right where you just clicked. */
export function NoteBox({ x, y, n, typed, ended: end, done }: { x: number; y: number; n: Note; /** every letter, so that it can be shown again */ typed: (text: string) => void; /** from here on it only fades out */ ended: () => void; done: (add: boolean) => void }) {
  const r = useRef<HTMLFormElement>(null), ended = useRef(false), [wording, setText] = useState(n.text)
  const X = Math.min(innerWidth - 296, Math.max(8, x)), Y = Math.min(innerHeight - 100, Math.max(8, y))
  useLayoutEffect(() => { animate(r.current, [{ opacity: 0, transform: "scale(.96)" }, { opacity: 1, transform: "none" }]); const o = r.current!.querySelector("input")!; o.focus(); o.setSelectionRange(o.value.length, o.value.length) }, [])
  const close = (add = false) => { if (ended.current) return; ended.current = true; end(); leave(r.current!, () => done(add)) }
  const add = (e: FormEvent) => {
    e.preventDefault()
    if (wording.trim()) patch({ notes: [...read().notes, { ...n, text: wording.trim(), k: "g" + ++noteCount }] })
    close(!!wording.trim())
    document.querySelector<HTMLElement>(".cmp textarea")?.focus({ preventScroll: true })
  }
  return createPortal(
    <form className="pop" ref={r} style={{ left: X, top: Y, transformOrigin: `${x - X}px ${y - Y + 20}px` }} onSubmit={add} onBlur={(e) => { if (!e.currentTarget.contains(e.relatedTarget) && !wording.trim()) close() }}>
      <input aria-label={$t`Note`} placeholder={$t`What should change here?`} value={wording} onChange={(e) => { setText(e.target.value); typed(e.target.value) }} onKeyDown={(e) => { if (e.key === "Escape") { e.stopPropagation(); close() } }} />
      <div><span className="dim"><NoteTime n={n} /></span><button className="primary sm">{$t`Add`}</button></div>
    </form>, document.body)
}
