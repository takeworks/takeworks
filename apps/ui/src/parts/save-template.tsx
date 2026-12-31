// Review what a template would keep from the open video, change it, then save. The server reads the build again, without calling the agent so it costs no turn.
import { useEffect, useLayoutEffect, useRef, useState, type FormEvent } from "react"
import { createPortal } from "react-dom"
import { notify, patch, send } from "@/lib/store"
import type { Template, Video } from "@/lib/types"
import { useBox } from "./use-box"
import { AgentReview } from "./agent-review"
import { ColourRow, fromPalette, type Colours } from "./colour-row"
import { $t } from "@/lib/i18n"
import { shownTemplates } from "@/lib/templates"

export function SaveTemplate({ p, done }: { p: Video; done: () => void }) {
  const { d, exit, ruler } = useBox(done), o = useRef<HTMLInputElement>(null), ds = useRef<HTMLDivElement>(null)
  const [cover, setCover] = useState(0), [visuals, setVisuals] = useState(true), [story, setPlace] = useState(false), [script, setError] = useState(""), [busy, setBusy] = useState(false)
  const [draft, setDraft] = useState<{ look: string; story: string; palette: string[] } | null>(null), [colours, setColours] = useState<Colours>([])
  const form = useRef<HTMLFormElement>(null), field = (n: string) => form.current?.elements.namedItem(n) as HTMLInputElement | HTMLTextAreaElement | null
  useLayoutEffect(() => o.current!.focus(), [])
  useEffect(() => { let on = true; send<NonNullable<typeof draft>>("templates", { review: p.id }).then((x) => { if (on) { setDraft(x); setColours(fromPalette(x.palette)) } }, (e) => on && setError((e as Error).message)); return () => { on = false } }, [p.id])
  const choices = (i: number) => { setCover(i); (ds.current!.children[i] as HTMLElement).focus() }
  const save = async (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault()
    if (busy) return
    setError(""); setBusy(true)
    try {
      const j = await send<{ slug: string; ds: Template[] }>("templates", { ...Object.fromEntries(new FormData(e.currentTarget)), from_video: p.id, cover, keep_visuals: visuals, keep_story: story, colours })
      patch({ templates: shownTemplates(j.ds) })
      exit()
      notify($t`Saved. Type #${j.ds.find((m) => m.slug === j.slug)!.name} to use it next time`)
    } catch (e) { setError((e as Error).message || $t`Could not save`); setBusy(false) }
  }
  return createPortal(
    <dialog className="sm_ lm" {...ruler} ref={d} aria-label={$t`Save as skill`}>
      <form ref={form} onSubmit={save}>
        <h2>{$t`Review and save as skill`}</h2>
        <p>{$t`In your next video, type # and pick this skill. The agent will draw in the same style.`}</p>
        <div className="cover" role="radiogroup" aria-label={$t`Skill cover`} ref={ds} onKeyDown={(e) => {
          const b = { ArrowRight: 1, ArrowLeft: -1 }[e.key], n = p.scenes!.length
          if (b) { e.preventDefault(); choices((cover + b + n) % n) }
        }}>
          {p.scenes!.map((c, i) => <button type="button" role="radio" key={i} aria-checked={i === cover} tabIndex={i === cover ? 0 : -1} aria-label={c.name} onClick={() => choices(i)}><img src={`/p/${p.id}/shots/${c.picture}?${p.version}`} alt="" /></button>)}
        </div>
        <label>{$t`Name`}<input name="name" ref={o} maxLength={40} required placeholder={$t`Example: Purple cartoon`} autoComplete="off" /></label>
        <label>{$t`Short description`}<input name="description" maxLength={120} placeholder={$t`A reminder of when to use it`} autoComplete="off" /></label>
        <AgentReview of={{ video: p.id }} disabled={!draft || busy} text={() => ({ look: field("look")?.value ?? draft!.look, story: field("story")?.value ?? draft!.story })}
          use={(r) => {
            for (const k of ["name", "description"] as const) { const e = field(k); if (e && !e.value.trim()) e.value = r[k] }
            for (const k of ["look", "story"] as const) { const e = field(k); if (e && r[k]) e.value = r[k] }
            setDraft((d) => d && { ...d, look: r.look, story: r.story || d.story })
          }} />
        <fieldset className="keep">
          <legend>{$t`What this skill keeps`}</legend>
          <label><input type="checkbox" checked={visuals} onChange={(e) => setVisuals(e.target.checked)} /><span><b>{$t`Style`}</b><small>{$t`Line work, colors, characters, motion`}</small></span></label>
          {visuals && <ColourRow v={colours} set={setColours} disabled={!draft} />}
          {visuals && <textarea name="look" rows={4} maxLength={4000} aria-label={$t`Style`} disabled={!draft} key={draft ? "look" : "wait"} defaultValue={draft?.look} placeholder={$t`Reading the video`} />}
          <label><input type="checkbox" checked={story} onChange={(e) => setPlace(e.target.checked)} /><span><b>{$t`Story`}</b><small>{$t`Opening, tone, ending`}</small></span></label>
          {story && <textarea name="story" rows={5} maxLength={4000} aria-label={$t`Story`} disabled={!draft} key={draft ? "story" : "wait2"} defaultValue={draft?.story} placeholder={$t`Reading the video`} />}
        </fieldset>
        <div className="err" role="alert" hidden={!script}>{script}</div>
        <footer><button type="button" className="gh cancelled" onClick={() => exit()}>{$t`Cancel`}</button><button className="primary" disabled={busy || !draft || (!visuals && !story)}>{$t`Save skill`}</button></footer>
      </form>
    </dialog>, document.body)
}
