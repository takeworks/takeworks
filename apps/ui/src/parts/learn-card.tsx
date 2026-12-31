// After a finished video was changed: the agent sums up what is worth keeping, and the person sends each line to the template, the project, every video, or nowhere.
import { useEffect, useMemo, useState } from "react"
import { go, loadTemplates, patch, useStore, work } from "@/lib/store"
import type { LearnPlace, Video } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { Editable } from "./channel-style"
import { Icon } from "./icon"
import { Pick, type OptionRow } from "./pick"
import { Shimmer, ThinkingGlyph } from "./thinking-glyph"

export function LearnCard({ p }: { p: Video }) {
  const x = p.lesson, st = x?.st ?? "", templates = useStore((s) => s.templates), project = useStore((s) => s.projectList.find((d) => d.id === p.project))
  const [edits, setEdits] = useState<Record<string, { text?: string; where?: LearnPlace }>>({}), [busy, setBusy] = useState(false), [isOpen, setOpen] = useState(false)
  useEffect(() => { void loadTemplates() }, [])
  useEffect(() => { setEdits({}); setOpen(false) }, [x?.lines])
  const follows = useMemo(() => templates.find((m) => m.own && m.slug === p.learned_template) ?? [...(p.templates ?? [])].reverse().filter((m) => m.look || m.story).map((m) => templates.find((k) => k.slug === m.slug)).find((m) => !!m), [templates, p.learned_template, p.templates])
  const places: OptionRow[] = [
    ...(follows ? [{ value: "template", label: `#${follows.name}`, description: follows.own ? $t`Updates your skill` : $t`Saves as your own copy` }] : []),
    ...(project ? [{ value: "project", label: project.name, description: $t`Every new video in this project` }] : []),
    { value: "all", label: $t`All projects`, description: $t`Every new video` }, { value: "video", label: $t`Only this video`, description: $t`Keeps nothing` }]
  const lines = (x?.lines ?? []).map((l) => ({ ...l, ...edits[l.id] })), keeps = lines.some((l) => l.where !== "video")
  const learn = async (d: object) => { if (busy) return; setBusy(true); try { if (await work("learn", d)) void loadTemplates() } finally { setBusy(false) } }
  const edit = (id: string, d: { text?: string; where?: LearnPlace }) => setEdits((e) => ({ ...e, [id]: { ...e[id], ...d } }))

  if (st === "running") return <div className="learnCard_" data-done="" role="status"><ThinkingGlyph id={`learn ${p.id}`} /><span><Shimmer text={$t`Reading what you changed`} /></span><button type="button" className="gh sm" onClick={() => void work("learn", { do: "stop" })}>{$t`Stop`}</button></div>
  // one line until the user wants to see it: it must not take the place of the conversation
  if (st === "ready" && !isOpen) return <div className="learnCard_" data-done="" role="group" aria-label={$t`Keep these for later videos?`}>
    <span>{$t`Keep these for later videos?`}</span>
    <button type="button" className="gh sm" aria-expanded={false} onClick={() => setOpen(true)}>{$t`View`}</button>
    <button type="button" className="gh sq" disabled={busy} data-tip={$t`Don’t keep`} aria-label={$t`Don’t keep`} onClick={() => void learn({ do: "dismiss" })}><Icon n="x" /></button>
  </div>
  if (st === "ready") return <div className="learnCard_ learn" role="group" aria-label={$t`Keep these for later videos?`}>
    <small>{$t`Keep these for later videos?`}</small>
    <ul>{lines.map((l) => <li key={l.id} data-off={l.where === "video" || undefined}><Editable v={l.text} save={(text: string) => edit(l.id, { text })} label={$t`Edit this line`} max={240} /><Pick name={$t`Where to keep it`} ds={places} v={places.some((o) => o.value === l.where) ? l.where : "video"} change={(w) => edit(l.id, { where: w as LearnPlace })} drawer /></li>)}</ul>
    <div><button type="button" className="primary sm" disabled={busy || !keeps} onClick={() => void learn({ do: "save", lines: lines.map(({ id, text, where }) => ({ id, text, where })) })}>{$t`Save`}</button><button type="button" className="gh sm" disabled={busy} onClick={() => void learn({ do: "dismiss" })}>{$t`Don’t keep`}</button></div>
  </div>
  if (p.can_learn) return <div className="learnCard_" data-done="" role="group" aria-label={$t`Keep these changes for later videos?`}>
    <span>{st === "failed" ? $t`The agent could not read the changes` : $t`Keep these changes for later videos?`}</span>
    <button type="button" className="sub sm" disabled={busy} data-tip={$t`Uses one short turn of your plan`} onClick={() => void learn({ do: "start" })}>{st === "failed" ? $t`Try again` : $t`View`}</button>
    <button type="button" className="gh sq" disabled={busy} aria-label={$t`Skip setup`} onClick={() => void learn({ do: "dismiss" })}><Icon n="x" /></button>
  </div>
  if (st === "nothing") return <div className="learnCard_" data-done="" role="status"><span>{$t`These changes only fit this video`}</span></div>
  if (st !== "kept") return null
  const kept = [x!.kept?.template && `#${x!.kept.template.name}`, lines.some((l) => l.where === "project") && project?.name, lines.some((l) => l.where === "all") && $t`all projects`].filter(Boolean).join(", ")
  const open = () => { if (x!.kept?.template) return go("store"); patch({ libraryTab: "style" }); go(lines.some((l) => l.where === "project") ? "project/" + p.project : "video") }
  return <div className="learnCard_" data-done="" role="status"><span>{$t`Kept for ${kept}`}</span><button type="button" className="gh sm" onClick={open}>{$t`View`}</button><button type="button" className="gh sm" disabled={busy} onClick={() => void learn({ do: "undo" })}>{$t`Undo`}</button></div>
}
