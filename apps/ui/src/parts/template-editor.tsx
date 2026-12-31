// Input box with tags: type # to call a template, type @ to mention an old video or project. The tag sits right in the sentence: the real text stays in the input box, and the layer behind only draws the pill in that spot,
// so typing Vietnamese and undo work as usual.
import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type FormEvent, type KeyboardEvent, type ReactNode, type TextareaHTMLAttributes } from "react"
import { createPortal } from "react-dom"
import { plain } from "@/lib/format"
import { animate } from "@/lib/motion"
import { mmss } from "@/lib/format"
import { patch, read, send, loadList, loadTemplates, useStore } from "@/lib/store"
import type { Template } from "@/lib/types"
import { append, keep, onChanged, unsent } from "@/lib/unsent"
import { templateType, templateRx, templateName, shownTemplates } from "@/lib/templates"
import { Icon } from "./icon"
import { clipIcon } from "./footage"
import { useBox } from "./use-box"
import { AgentReview } from "./agent-review"
import { ColourRow, fromPalette, withoutColours, type Colours } from "./colour-row"
import { levels, loadClips, stem, visible, visibleFolders } from "@/lib/footage"
import { TemplateText } from "./common"
import { CellButton } from "./cell-button"
import { $t } from "@/lib/i18n"

const NET = ["fontFamily", "fontSize", "fontWeight", "fontVariantNumeric", "lineHeight", "letterSpacing", "paddingTop", "paddingRight", "paddingBottom", "paddingLeft"] as const
/** One row in the picker: a template (#), an old video or a project (@). */
type Row = { d: "#" | "@"; k: string; name: string; about: string; captions: string; picture?: string; iconNode?: ReturnType<typeof clipIcon> | "open"; m?: Template }
const shortName = (s: string) => plain(s).replace(/[\s-]/g, "")

/** Returns the pieces to place in the form: o (input box), button (# button), board (picker). box: whose words they are. pictureOnly: show only templates that have a visual part. */
export function useTemplateInput({ box: owner, pictureOnly = false, folderPick, onKeyDown, ...ruler }: { box: string; pictureOnly?: boolean; /** open the folder picker */ folderPick?: () => void } & TextareaHTMLAttributes<HTMLTextAreaElement>): {
  o: ReactNode; button: ReactNode; board: ReactNode; about: React.RefObject<HTMLTextAreaElement | null>; /** put @name at the caret */ mention: (name: string) => void; v: string; setText: (s: string) => void; hasText: boolean
} {
  const COLORS = useStore((s) => s.templates), T = useMemo(() => templateName(COLORS), [COLORS]), id = useId(), CL = useStore((s) => s.clips), FD = useStore((s) => s.folders), doneC = useStore((s) => (s.id ? s.p?.project : s.openProject) ?? null), listV = useStore((s) => s.ds), DA = useStore((s) => s.projectList), opening = useStore((s) => s.id)
  const V = useMemo(() => [...listV.filter((p) => p.id !== opening).map((p) => p.name), ...DA.map((d) => d.name), ...FD.filter((f) => levels(opening, doneC).includes(f.scope)).map((f) => f.name), ...visible(CL, levels(opening, doneC)).flatMap((c) => [c.name, stem(c.name)])], [listV, DA, opening, CL, FD, doneC])
  const about = useRef<HTMLTextAreaElement>(null), back = useRef<HTMLDivElement>(null), box = useRef<HTMLDivElement>(null), listR = useRef<HTMLDivElement>(null)
  const [v, showV] = useState(unsent(owner).text), [i, setI] = useState(0), [L, setL] = useState<Row[] | null>(null), [kind, setKind] = useState<"#" | "@">("#"), [up, setUp] = useState(false)
  const [draft, setDraft] = useState<{ m?: Template; d: Head | null } | null>(null)
  const discard = useRef(-1) // the # spot where the user pressed Esc: do not reopen it
  type Head = { a: number; b: number; q: string; mode: boolean; d: "#" | "@" }

  useEffect(() => { void loadTemplates(); void loadClips() }, [])
  const needsInstall = () => {
    const t = about.current, n = back.current
    if (!t || !n) return
    const c = getComputedStyle(t)
    for (const k of NET) n.style[k] = c[k]
    n.style.width = t.clientWidth + "px"
    n.style.transform = `translateY(${-t.scrollTop}px)`
  }
  useLayoutEffect(needsInstall)
  useEffect(() => { const clear = new ResizeObserver(needsInstall); clear.observe(about.current!); return () => clear.disconnect() }, [])

  const setV = (text: string) => { keep(owner, { text }); showV(text) }, setText = (s: string) => { if (about.current) about.current.value = s; setV(s) }
  useEffect(() => onChanged(() => { const { text } = unsent(owner); if (about.current?.value !== text) setText(text) }), [owner])
  const swap = (a: number, b: number, t: string) => {
    const e = about.current!
    e.focus(); e.setSelectionRange(a, b)
    if (!document.execCommand(t ? "insertText" : "delete", false, t)) { e.setRangeText(t, a, b, "end"); e.dispatchEvent(new InputEvent("input", { bubbles: true })) }
  }
  const card = () => { const x = templateRx(T, V); return x ? [...about.current!.value.matchAll(x)].map((m) => ({ a: m.index, b: m.index + m[0].length })) : [] }
  const head = (): Head | null => {
    const e = about.current!, p = e.selectionStart
    if (p !== e.selectionEnd || card().some((t) => p > t.a && p <= t.b)) return null
    const m = /(?:^|\s)([#@])((?:[^\s#@][^#@\n]{0,40})?)$/.exec(e.value.slice(0, p))
    return m && { a: p - m[2]!.length - 1, b: p, q: shortName(m[2]!), mode: /\s/.test(m[2]!), d: m[1] as "#" | "@" }
  }
  const close = () => {
    if (!L) return
    const a = animate(box.current, [{ opacity: 1 }, { opacity: 0 }], { duration: 120 })
    if (a) a.onfinish = () => setL(null); else setL(null)
  }
  const find = () => {
    const d = head()
    if (!d || d.a === discard.current) { if (!d) discard.current = -1; return close() }
    discard.current = -1
    const K: Row[] = d.d === "#"
      ? COLORS.filter((m) => (!pictureOnly || m.look || m.captions || m.rules) && (d.mode ? shortName(m.name).startsWith(d.q) : shortName(m.name).includes(d.q) || m.slug.replace(/-/g, "").includes(d.q))).map((m) => ({ d: "#", k: m.slug, name: m.name, about: m.description, captions: templateType(m), m }))
      : [...visibleFolders(levels(opening, doneC)).filter((f) => shortName(f.name).includes(d.q)).map((f): Row => ({ d: "@", k: f.id, name: f.name, about: "", captions: f.state === "ready" ? $t`${f.files} file(s)` : $t`Not found`, iconNode: "open" })),
         ...visible(read().clips, levels(opening, doneC)).filter((c) => shortName(c.name).includes(d.q)).slice(0, 12).map((c): Row => ({ d: "@", k: c.id, name: c.name, about: "", captions: c.seconds ? mmss(c.seconds) : $t`Photo`, picture: c.kind === "audio" ? "" : `/footage/${c.id}/thumb`, iconNode: clipIcon(c) })),
         ...read().ds.filter((p) => p.id !== read().id && shortName(p.name).includes(d.q)).slice(0, 30).map((p): Row => ({ d: "@", k: p.id, name: p.name, about: "", captions: p.duration ? mmss(p.duration) : "", picture: p.picture ? `/p/${p.id}/shots/${p.picture}?${p.version}` : "" })),
         ...read().projectList.filter((x) => shortName(x.name).includes(d.q)).map((x): Row => ({ d: "@", k: "da-" + x.id, name: x.name, about: "", captions: "Project" }))]
    if (d.d === "@" && !L) void loadList().catch(() => {})
    setKind(d.d)
    if (!K.length && d.q) return close()
    box.current?.getAnimations().forEach((a) => { a.onfinish = null; a.cancel() })
    if (!L) setUp(about.current!.form!.getBoundingClientRect().bottom + 300 > innerHeight)
    setI(0); setL(K)
  }
  const open = !!L
  useLayoutEffect(() => { if (open) animate(box.current, [{ opacity: 0, transform: `translateY(${up ? 6 : -6}px)` }, { opacity: 1, transform: "none" }]) }, [open])
  useLayoutEffect(() => {
    const D = listR.current, e = D?.children[i] as HTMLElement | undefined
    if (!D || !e) return
    if (e.offsetTop < D.scrollTop) D.scrollTop = e.offsetTop - 4
    else if (e.offsetTop + e.offsetHeight > D.scrollTop + D.clientHeight) D.scrollTop = e.offsetTop + e.offsetHeight - D.clientHeight + 4
  }, [i, L])

  const insert = (m: Pick<Row, "d" | "name">, d = head()) => {
    const e = about.current!, a = d ? d.a : e.selectionStart, b = d ? d.b : e.selectionEnd, after = e.value.slice(b), gapAfter = /^\s/.test(after)
    swap(a, b, (a && !/\s$/.test(e.value.slice(0, a)) ? " " : "") + m.d + m.name + (gapAfter ? "" : " "))
    if (gapAfter) e.selectionStart = e.selectionEnd = e.selectionEnd + 1
    setL(null)
    requestAnimationFrame(() => animate([...(back.current?.querySelectorAll(".mt") ?? [])].find((x) => x.textContent!.toLowerCase() === (m.d + m.name).toLowerCase()), [{ opacity: 0.2 }, { opacity: 1 }]))
  }
  const draftDone = (x: Template | null) => {
    const { m, d } = draft!
    setDraft(null)
    about.current!.focus()
    if (!x) return
    if (!m) return insert({ d: "#", name: x.name }, d)
    for (const t of card().reverse()) if (about.current!.value.slice(t.a + 1, t.b).toLowerCase() === m.name.toLowerCase()) swap(t.a, t.b, "#" + x.name)
  }
  // While the picker is open, Enter and Tab select the template. Backspace right after a tag deletes the whole tag
  const shortcut = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.nativeEvent.isComposing) return
    if (!L) {
      const p = e.currentTarget.selectionStart
      const t = e.key === "Backspace" && !e.altKey && !e.metaKey && p === e.currentTarget.selectionEnd && card().find((t) => t.b === p)
      if (t) { e.preventDefault(); return swap(t.a, t.b, "") }
      return onKeyDown?.(e)
    }
    const n = L.length
    if ((e.key === "ArrowDown" || e.key === "ArrowUp") && n) setI((i + (e.key === "ArrowDown" ? 1 : n - 1)) % n)
    else if ((e.key === "Enter" || e.key === "Tab") && !e.shiftKey && n) insert(L[i])
    else if (e.key === "Escape") { discard.current = head()?.a ?? -1; close() }
    else return onKeyDown?.(e)
    e.preventDefault(); e.stopPropagation()
  }
  const pressButton = (kt: "#" | "@" = "#") => {
    const e = about.current!
    e.focus()
    if (L) return close()
    discard.current = -1
    if (head()) return find()
    const p = e.selectionStart
    swap(p, e.selectionEnd, (p && !/\s$/.test(e.value.slice(0, p)) ? " " : "") + kt)
  }
  const x = templateRx(T, V)
  return {
    about, v, setText, mention: (name) => { if (!about.current) return append(owner, `@${name} `); about.current.focus(); insert({ d: "@", name }) }, hasText: !!(x ? v.replace(x, "") : v).trim(),
    o: (
      <div className="tokenBox_">
        <div className="mn_" aria-hidden="true" ref={back}><TemplateText t={v} name={T} mentions={V} />{"\u200b"}</div>
        <textarea {...ruler} ref={about} defaultValue={v} aria-autocomplete="list" aria-expanded={open} aria-controls={id} aria-activedescendant={L?.[i] ? `${id}-${i}` : undefined}
          onInput={(e: FormEvent<HTMLTextAreaElement>) => { setV(e.currentTarget.value); find() }} onClick={find} onKeyDown={shortcut} onScroll={needsInstall}
          onKeyUp={(e) => { if (/^(Arrow(Left|Right)|Home|End)$/.test(e.key)) find() }} onBlur={() => setTimeout(() => { if (document.activeElement !== about.current) setL(null) }, 120)} />
      </div>
    ),
    button: <CellButton music={$t`Insert skill`} shortcut="#" icon={<b className="hashSign_">#</b>} onPointerDown={(e) => e.preventDefault()} onClick={() => pressButton()} />,
    board: <>
      <div className={`mb${up ? " up" : ""}`} hidden={!L} ref={box} onPointerDown={(e) => e.preventDefault()}>
        <div className="mbl" role="listbox" aria-label={kind === "#" ? $t`Skill` : $t`Files, videos and projects`} id={id} ref={listR}>
          {L?.map((m, k) => (
            <div role="option" key={m.k} id={`${id}-${k}`} className={m.d === "@" ? "mbv_" : undefined} aria-selected={k === i} onPointerMove={() => k !== i && setI(k)} onClick={() => insert(m)}>
              {m.d === "@" && (m.picture ? <img src={m.picture} alt="" loading="lazy" /> : <i><Icon n={m.iconNode ?? (m.captions === "Project" ? "open" : "shortcut")} /></i>)}
              <b>{m.name}</b>{m.d === "#" && <span>{m.about}</span>}<small>{m.captions}</small>
              {m.m?.own && <button type="button" tabIndex={-1} aria-label={$t`Edit skill ${m.name}`} onClick={(e) => { e.stopPropagation(); setDraft({ m: m.m, d: head() }); setL(null) }}>{$t`Edit`}</button>}
            </div>
          ))}
        </div>
        {kind === "#" ? <button type="button" className="mbn" tabIndex={-1} onClick={() => { setDraft({ d: head() }); setL(null) }}><Icon n="plus" />{$t`Create your own skill`}</button>
          : folderPick && <button type="button" className="mbn" tabIndex={-1} onClick={() => { const d = head(); if (d) swap(d.a, d.b, ""); setL(null); folderPick() }}><Icon n="open" />{$t`Add a folder from this computer`}</button>}
      </div>
      {draft && <TemplateEditor m={draft.m} done={draftDone} />}
    </>,
  }
}

/** Template editor sheet: name, a one-sentence description, then the storytelling style and visuals. Leaving either of the last two empty is fine. */
export function TemplateEditor({ m, done }: { m?: Template; done: (x: Template | null) => void }) {
  const f = useRef<HTMLFormElement>(null), { d, exit, ruler } = useBox(() => done(null))
  const [script, setError] = useState(""), [busy, setBusy] = useState(false), [colours, setColours] = useState<Colours>(() => fromPalette(m?.palette))
  useLayoutEffect(() => (f.current!.elements.namedItem("name") as HTMLElement).focus(), [])
  const save = async (e: FormEvent) => {
    e.preventDefault(); e.stopPropagation()
    if (busy) return
    setError(""); setBusy(true)
    try {
      const j = await send<{ slug: string; ds: Template[] }>("templates", { ...Object.fromEntries(new FormData(f.current!)), slug: m?.slug, colours })
      patch({ templates: shownTemplates(j.ds) })
      exit(() => done(j.ds.find((q) => q.slug === j.slug) ?? null))
    } catch (e) { setError((e as Error).message || $t`Could not save`); setBusy(false) }
  }
  return createPortal(
    <dialog className="sm_" {...ruler} ref={d} aria-label={m ? $t`Edit skill` : $t`New skill|action`}>
      <form ref={f} onSubmit={save}>
        <h2>{m ? $t`Edit skill` : $t`Your skill`}</h2>
        <p>{$t`Write it once, then type # to use it. Fill in at least one of the four parts below.`}</p>
        <label>{$t`Name`}<input name="name" maxLength={40} required placeholder={$t`Example: Grandma's stories`} autoComplete="off" defaultValue={m?.name} /></label>
        <label>{$t`Short description`}<input name="description" maxLength={120} placeholder={$t`A reminder of when to use it`} autoComplete="off" defaultValue={m?.description} /></label>
        {m && (!!m.pictures?.length || !!m.ref_frames?.length) && <AgentReview of={{ slug: m.slug }} disabled={busy} text={() => { const F = f.current!.elements, g = (k: string) => (F.namedItem(k) as HTMLTextAreaElement).value; return { look: g("look"), story: g("story") } }}
          use={(r) => { const F = f.current!.elements; for (const k of ["look", "story"] as const) { const e = F.namedItem(k) as HTMLTextAreaElement; if (r[k] && (k === "look" || e.value.trim())) e.value = r[k] } }} />}
        <label>{$t`Story`}<textarea name="story" rows={4} maxLength={4000} placeholder={$t`How it opens, how it sounds, how it ends`} defaultValue={m?.story} /></label>
        <label>{$t`Style`}<textarea name="look" rows={4} maxLength={4000} placeholder={$t`Material, colors, characters, how things move`} defaultValue={withoutColours(m?.look)} /></label>
        <div className="colourField"><span>{$t`Color`}</span><ColourRow v={colours} set={setColours} /></div>
        <label>{$t`Captions`}<textarea name="captions" rows={3} maxLength={4000} placeholder={$t`Font, color, position, how words appear`} defaultValue={m?.captions} /></label>
        <label>{$t`Rule`}<textarea name="rules" rows={3} maxLength={4000} placeholder={$t`What must always hold, whatever the style`} defaultValue={m?.rules} /></label>
        <div className="err" role="alert" hidden={!script}>{script}</div>
        <footer><button type="button" className="gh cancelled" onClick={() => exit()}>{$t`Cancel`}</button><button className="primary" disabled={busy}>{$t`Save skill`}</button></footer>
      </form>
    </dialog>, document.body)
}
