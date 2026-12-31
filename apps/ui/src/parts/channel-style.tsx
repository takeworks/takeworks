// The Style tab of a project, and of "All videos" for what every video shares. Edits in place, no Save button.
import { useEffect, useRef, useState, type FormEvent } from "react"
import { leave } from "@/lib/motion"
import { notify, go, send, loadTemplates, useStore } from "@/lib/store"
import type { Track, Project, EnglishVoice, StyleLine } from "@/lib/types"
import { newLine, saveStyle, SHARED, useLines } from "@/lib/style"
import { $t, EN, voiceNote } from "@/lib/i18n"
import { Icon } from "./icon"
import { Pick, type OptionRow } from "./pick"
import { List, Gap } from "./common"

/** Text that grows with what is typed. Saves on blur or Enter, Escape puts the old text back. */
export function Editable({ v, save, label, hint, max, big }: { v: string; save: (v: string) => void; label: string; hint?: string; max: number; big?: boolean }) {
  const [s, setS] = useState(v), cancel = useRef(false)
  useEffect(() => setS(v), [v])
  return <textarea className={big ? "stWho" : "stText"} rows={1} value={s} maxLength={max} aria-label={label} placeholder={hint} spellCheck={false} onChange={(e) => setS(e.target.value.replace(/\n/g, " "))}
    onKeyDown={(e) => { if (e.key === "Enter" && !e.nativeEvent.isComposing) { e.preventDefault(); e.currentTarget.blur() } if (e.key === "Escape") { cancel.current = true; e.currentTarget.blur() } }}
    onBlur={() => { const x = s.trim(); if (cancel.current || (!x && !big)) setS(v); else if (x !== v) save(x); cancel.current = false }} />
}

function Line({ r, act, name, edit, ref }: { r: StyleLine; act: () => void; name: string; edit?: (t: string) => void; ref?: React.Ref<HTMLElement> }) {
  return <li className="stLine" ref={ref as React.Ref<HTMLLIElement>}><div>{edit ? <Editable v={r.t} save={edit} label={$t`Edit this line`} max={240} /> : <p>{r.t}</p>}{r.from_video && <small>{$t`From “${r.from_video}”`}</small>}</div><button className="gh sm" aria-label={`${name}: ${r.t}`} onClick={act}>{name}</button></li>
}

export function ChannelStyle({ d }: { d?: Project }) {
  const id = d?.id ?? SHARED, common = useStore((s) => s.shared), { own, shared, off } = useLines(d), rules = d ? own : common.rules
  const [text, setText] = useState(""), [open, setOpen] = useState(false)
  const add = (e: FormEvent) => { e.preventDefault(); const t = text.trim(); if (!t) return; setText(""); if (!rules.some((r) => r.t.toLowerCase() === t.toLowerCase())) void saveStyle(id, { rules: [...rules, newLine(t)] }) }
  const remove = (r: StyleLine) => { const i = rules.indexOf(r), left = rules.filter((x) => x !== r); void saveStyle(id, { rules: left }).then((ok) => ok && notify($t`Line removed`, () => void saveStyle(id, { rules: [...left.slice(0, i), r, ...left.slice(i)] }))) }
  return (
    <div className="st_">
      <section>
        <h2>{$t`Who it's for and how it sounds`}</h2>
        <Editable big v={d ? d.who : common.who} save={(who) => void saveStyle(id, { who })} label={$t`Who it's for and how it sounds`} max={400} hint={(d && common.who) || $t`For example: busy people. Talk like a friend, never lecture`} />
      </section>
      <section>
        <h2>{$t`Always remember`}</h2>
        <ul><List ds={rules} lock={(r) => r.id} go={leave}>{(r) => <Line r={r} name={$t`Discard`} act={() => remove(r)} edit={(t) => void saveStyle(id, { rules: rules.map((x) => (x.id === r.id ? { ...x, t } : x)) })} />}</List></ul>
        <form className="stAdd" onSubmit={add}><input value={text} onChange={(e) => setText(e.target.value)} maxLength={240} aria-label={$t`Add a line`} placeholder={rules.length ? $t`Words, voice, pictures: say it your way` : $t`For example: never use slang`} autoComplete="off" /><button className="sub sm" disabled={!text.trim()}>{$t`Add`}</button></form>
      </section>
      {d && common.rules.length > 0 && <section className="stShared">
        <button className="stMore" aria-expanded={open} onClick={() => setOpen(!open)}>{$t`Plus ${shared.length} shared by all your videos`}<Icon n="chevron" /></button>
        <Gap open={open}><ul>
          {shared.map((r) => <Line key={r.id} r={r} name={$t`Not here`} act={() => void saveStyle(id, { off: [...(d.off ?? []), r.id] })} />)}
          {off.map((r) => <Line key={r.id} r={r} name={$t`Use again`} act={() => void saveStyle(id, { off: (d.off ?? []).filter((x) => x !== r.id) })} />)}
          <li><button className="gh sm" onClick={() => go("video")}>{$t`Edit shared lines`}</button></li>
        </ul></Gap>
      </section>}
      {d && <LookAndVoice d={d} />}
      <p className="stNote">{$t`Applies to videos you make from now on. Older videos stay as they are.`}</p>
    </div>
  )
}

/** Things you have to see or hear to choose: template, voices, music. */
function LookAndVoice({ d }: { d: Project }) {
  const templates = useStore((s) => s.templates), hasKey = useStore((s) => !!s.settings?.has_key), audio = useRef<HTMLAudioElement | null>(null)
  const [voices, setVoices] = useState<EnglishVoice[] | null>(null), [music, setMusic] = useState<Track[]>([]), [playing, setPlaying] = useState(""), [problem, setProblem] = useState("")
  useEffect(() => { void loadTemplates(); send<Track[]>("music").then(setMusic, () => {}); const stop = () => { audio.current?.pause(); setPlaying("") }; addEventListener("hide-window", stop); return () => { removeEventListener("hide-window", stop); audio.current?.pause() } }, [])
  useEffect(() => { setProblem(""); send<EnglishVoice[]>("voice").then(setVoices, (e: Error) => setProblem(e.message)) }, [hasKey])
  const play = (k: string, src: string, from = 0) => {
    audio.current?.pause()
    if (playing === k) return setPlaying("")
    const x = (audio.current = new Audio(src)), end = () => { if (audio.current === x) setPlaying("") }
    x.onended = end; x.onerror = () => { end(); notify($t`Could not play the preview`) }
    if (from) x.onloadedmetadata = () => { x.currentTime = from }
    setPlaying(k); x.play().catch(() => {})
  }
  const set = (x: Parameters<typeof saveStyle>[1]) => { audio.current?.pause(); setPlaying(""); void saveStyle(d.id, x) }
  const voiceList = (k: "vi" | "en", now: string, first: OptionRow): OptionRow[] => [first, ...[...(now && !voices?.some((g) => g.id === now) ? [{ id: now, name: d.voice_names[now] ?? $t`Selected voice`, about: "", preview: "" } as EnglishVoice] : []), ...(voices ?? []).filter((g) => g.id === now || (k === "en" ? !g.other : !!g.other))].map((g) => ({ value: g.id, label: g.name, description: voiceNote(g.about) || undefined, keywords: voiceNote(g.about) }))]
  const Row = ({ k, name, list, v, on, src, from, note }: { k: string; name: string; list: OptionRow[]; v: string; on: (v: string) => void; src?: string; from?: number; note?: string }) => (
    <div className="stRow"><span><label htmlFor={`st-${k}`}>{name}</label>{note && <small>{note}</small>}</span>{src && <button className="gh sm" aria-label={`${playing === k ? $t`Stop` : $t`Preview|sound`} ${name}`} onClick={() => play(k, src, from)}><Icon n={playing === k ? "stop" : "play"} />{playing === k ? $t`Stop` : $t`Preview|sound`}</button>}<div className="stPick"><Pick id={`st-${k}`} v={v} change={on} ds={list} /></div></div>)
  const sample = (i: string) => voices?.find((g) => g.id === i)?.preview || undefined, live = music.find((x) => x.code === d.music)
  const en = Row({ k: "en", name: $t`English voice`, v: d.english_voice, on: (english_voice) => set({ english_voice }), src: sample(d.english_voice), list: voiceList("en", d.english_voice, { value: "", label: $t`Same as Settings` }) })
  const vi = Row({ k: "vi", name: $t`Vietnamese voice`, v: d.eleven_voice, on: (eleven_voice) => set({ eleven_voice }), src: sample(d.eleven_voice), note: d.eleven_voice ? $t`ElevenLabs voice, about 250 credits per minute of video.` : undefined, list: voiceList("vi", d.eleven_voice, { value: "", label: $t`On-device voice`, description: $t`Free` }) })
  return (
    <section>
      <h2>{$t`Look and voice`}</h2>
      <div className="stSet">
        {Row({ k: "templates", name: $t`Skill`, v: d.template, on: (template) => set({ template }), list: [{ value: "", label: $t`Decide per idea` }, ...templates.map((m) => ({ value: m.slug, label: m.name, description: m.description || undefined }))] })}
        {EN ? <>{en}{vi}</> : <>{vi}{en}</>}
        {templates.find((m) => m.slug === d.template)?.pack === "paintings" && Row({ k: "music", name: $t`Music`, v: d.music, on: (track) => set({ music: track }), src: live && `/music/${live.code}.m4a`, from: live && Math.max(0, live.drop_at - 4), list: [{ value: "", label: $t`A different track each time` }, ...music.map((x) => ({ value: x.code, label: x.name, description: $t`${Math.round(x.bpm)} BPM` }))] })}
      </div>
      {problem && <p className="err" role="alert">{problem}</p>}
    </section>
  )
}
