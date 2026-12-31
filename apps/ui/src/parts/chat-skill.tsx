// The same learning result belongs in the start chat and beside an open video.
import { useEffect, useRef, useState, useSyncExternalStore } from "react"
import { chatSkill, dismiss, insertSkill, listen, isReading } from "@/lib/chat-skill"
import { useStore } from "@/lib/store"
import { $t } from "@/lib/i18n"
import { ReportButton } from "./problem-report"
import { TemplateEditor } from "./template-editor"
import "./chat-skill.css"

export function useReading(box: string) {
  return useSyncExternalStore(listen, () => isReading(box))
}

export function SkillReply({ box, retry, scroll }: { box: string; retry: () => void; scroll?: () => void }) {
  const card = useSyncExternalStore(listen, () => chatSkill(box))
  const videos = useStore(s => s.ds), templates = useStore(s => s.templates)
  const file = useRef<HTMLInputElement>(null), [editing, edit] = useState(false)
  useEffect(() => { if (card) scroll?.() }, [card, scroll])
  if (!card) return null
  const m = templates.find(x => x.slug === card.skill?.slug) ?? card.skill
  return <article className="skillReply" aria-live="polite">
    <small>{card.text}</small>
    {card.step && <b>{card.step}</b>}
    {card.stop && <div><button type="button" className="sub sm" onClick={card.stop}>{$t`Stop`}</button></div>}
    {card.missing && <>
      <b>{$t`Which video should I learn from? Send a link, attach a file or choose a video.`}</b>
      <input hidden ref={file} type="file" accept="video/*,.mkv" onChange={e => { const f = e.target.files?.[0]; if (f) card.choose?.({ file: f }) }} />
      <div>
        <button className="sub sm" onClick={() => file.current?.click()}>{$t`Choose file`}</button>
        <select aria-label={$t`Your videos`} defaultValue="" onChange={e => card.choose?.({ video: e.target.value })}>
          <option value="" disabled>{$t`Your videos`}</option>
          {videos.filter(v => v.mp4 && !v.running).map(v => <option key={v.id} value={v.id}>{v.name}</option>)}
        </select>
      </div>
    </>}
    {card.error && <p role="alert" className="errorText_">{card.error}</p>}
    {m && <>
      <b>#{m.name}</b><p>{m.description}</p>
      <div className="skillFrames">{(m.ref_frames ?? m.pictures)?.map(src => <img key={src} src={src} alt="" />)}</div>
      {editing && <TemplateEditor m={m} done={() => edit(false)} />}
    </>}
    {!card.step && <div>
      {(card.retry || card.resubmit) && <button className="sub sm" onClick={card.retry ?? retry}>{$t`Try again`}</button>}
      {card.error && <ReportButton failed={{ error: card.cause ?? card.error, request: card.text }} />}
      {m && <><button className="sub sm" onClick={() => edit(true)}>{$t`View and edit`}</button>
        <button className="primary sm" onClick={() => insertSkill(box, m.name)}>{$t`Use this skill`}</button></>}
      <button className="gh sm" onClick={() => dismiss(box)}>{$t`Close`}</button>
    </div>}
  </article>
}
