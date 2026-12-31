import { cloneElement, Fragment, useEffect, useLayoutEffect, useRef, useState, type Key, type ReactElement, type ReactNode, type Ref } from "react"
import { clock, mmss } from "@/lib/format"
import { setDigits, appear, leave } from "@/lib/motion"
import { patch as setStore, elapsed, useStore } from "@/lib/store"
import type { Note } from "@/lib/types"
import { templateRx } from "@/lib/templates"
import { $t } from "@/lib/i18n"

/** Digits that slide when they change. */
export function NumberBox({ t, c = "" }: { t: string; c?: string }) {
  const r = useRef<HTMLElement>(null)
  useLayoutEffect(() => setDigits(r.current, t))
  return <i className={`number ${c}`} ref={r} />
}
/** Clock that counts up from a server time mark. */
export function ElapsedTime({ started, card: Card = "i" }: { started?: number; card?: "i" | "small" }) {
  const r = useRef<HTMLElement>(null)
  useEffect(() => {
    if (!started) return
    const f = () => setDigits(r.current, clock(elapsed(started)))
    f()
    const h = setInterval(f, 1000)
    return () => clearInterval(h)
  }, [started])
  return <Card className="number" ref={r as Ref<never>} />
}
export const NoteTime = ({ n }: { n: Pick<Note, "a" | "b" | "at" | "name"> }) => <>{n.name && <b className="noteName">{n.name}</b>}<time>{mmss(n.at ?? n.a)}{n.b ? "–" + mmss(n.b) : ""}</time></>

/** Plain text, #Template tags and @Video members sit inside the sentence. */
export function TemplateText({ t, name, mentions }: { t: string; name?: string[]; /** name of an old video called with @ */ mentions?: string[] }) {
  const x = templateRx(name ?? [], mentions)
  if (!x) return <>{t}</>
  const o: ReactNode[] = []
  let k = 0
  for (const m of t.matchAll(x)) { o.push(t.slice(k, m.index), <span className="mt" key={m.index}>{m[0]}</span>); k = m.index + m[0].length }
  return <>{o}{t.slice(k)}</>
}

/** List with items entering and leaving. New parts animate in, removed parts stay until they finish leaving. The first paint stays still. */
export function List<T>({ ds, lock, mentions = appear, go, children }: {
  ds: readonly T[]; lock: (x: T, i: number) => Key; mentions?: (e: HTMLElement) => void
  go?: (e: HTMLElement, done: () => void) => void; children: (x: T, i: number) => ReactElement<{ ref?: Ref<HTMLElement> }>
}) {
  const head = useRef(true)
  const [st, patch] = useState<{ ds: readonly T[]; out: { x: T; i: number; k: Key }[] }>({ ds, out: [] })
  if (st.ds !== ds) {
    const installed = new Set(ds.map(lock)), old = go ? st.ds.map((x, i) => ({ x, i, k: lock(x, i) })) : []
    patch({ ds, out: [...st.out, ...old].filter((o) => !installed.has(o.k)) })
  }
  useEffect(() => { head.current = false }, [])
  const L = ds.map((x, i) => ({ x, i, k: lock(x, i), out: false }))
  for (const o of st.out) if (!L.some((x) => x.k === o.k)) L.splice(Math.min(o.i, L.length), 0, { ...o, out: true })
  return <>{L.map((o) => (
    <Part key={o.k} head={head} out={o.out} mentions={mentions} go={go} done={() => patch((s) => ({ ...s, out: s.out.filter((y) => y.k !== o.k) }))}>{children(o.x, o.i)}</Part>
  ))}</>
}
function Part({ head, out, mentions, go, done, children }: {
  head: { current: boolean }; out: boolean; mentions: (e: HTMLElement) => void; go?: (e: HTMLElement, done: () => void) => void; done: () => void
  children: ReactElement<{ ref?: Ref<HTMLElement> }>
}) {
  const r = useRef<HTMLElement>(null)
  useLayoutEffect(() => { if (!head.current && r.current) mentions(r.current) }, [])
  useLayoutEffect(() => { if (out && r.current) { if (go) go(r.current, done); else done() } }, [out])
  return cloneElement(children, { ref: r })
}

export const Gap = ({ open, c = "", children }: { open: boolean; c?: string; children: ReactNode }) => (
  <div className={`fold ${c}`} data-open={open ? "" : undefined} inert={!open}><div>{children}</div></div>
)
export function Notice() {
  const notify = useStore((s) => s.notify), lost = useStore((s) => s.lost)
  const [ds, patch] = useState<{ k: number; s: string; onUndo?: () => void }[]>([])
  useEffect(() => patch(notify ? [notify] : []), [notify])
  return <Fragment>
    <List ds={ds} lock={(x) => x.k} go={leave}>{(x) => <div className="toast" role="status">{x.s}{x.onUndo && <button onClick={() => { x.onUndo!(); setStore({ notify: null }) }}>{$t`Undo`}</button>}</div>}</List>
    {lost && <div className="toast" id="lost" role="status">{$t`Lost connection to the app. Quit TakeWorks and open it again`}</div>}
  </Fragment>
}
