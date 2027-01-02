import { routeSkill } from "@/lib/chat-skill"
import { SkillReply, useReading } from "@/parts/chat-skill"
import { CellButton } from "@/parts/cell-button"
import { hasEnglishVoice } from "@/parts/setup"
import { BrandMark } from "@/parts/logo"
import { QuotaButton } from "@/parts/quota-button"
import { ModelButton } from "@/parts/model-button"
import { useEffect, useRef, useState, type FormEvent } from "react"
import { serverText } from "@/lib/format"
import { notify, setProject, go, call, carry, rememberSpot, loadTemplates, read, useStore } from "@/lib/store"
import type { Video } from "@/lib/types"
import { append, giveBack, START, unsent } from "@/lib/unsent"
import { Icon } from "@/parts/icon"
import { LeadText } from "@/parts/pick"
import { sendPictures, useAttachments } from "@/parts/attachments"
import { FootagePicker } from "@/parts/footage"
import { useTemplateInput } from "@/parts/template-editor"
import { AspectPicker } from "@/parts/aspect-picker"
import { ASPECTS } from "@/lib/aspect"
import { hasAgent } from "@/lib/has-agent"
import { editByHand, HandStart } from "./hand-start"
import { StyleChip } from "@/parts/style-chip"
import { FillInEntry } from "@/parts/fill-in-form"
import { $t, EN } from "@/lib/i18n"

export const EXAMPLES = [$t`Why cats push things off tables`, $t`Why yawning is contagious`, $t`Who invented the ballpoint pen`]

/** Without an agent there is nothing to type an idea for. The idea from the welcome screens waits until there is one. */
export const StartPage = () => (useStore((s) => hasAgent(s.settings)) ? <IdeaStart /> : <HandStart />)

function IdeaStart() {
  const project_ = useStore((s) => s.openProject), d = useStore((s) => s.projectList.find((x) => x.id === s.openProject)), needsKey = useStore((s) => EN && !!s.settings && !hasEnglishVoice(s.settings)), missing = useStore((s) => !!s.settings && !s.settings.ready), [busy, setBusy] = useState(false), [converting, setConverting] = useState(false), [aspect, setAspect] = useState(() => (ASPECTS[localStorage.skAspect] ? localStorage.skAspect as string : "9x16")), pickedByHand = useRef(false), [skipStyle, setSkipStyle] = useState(false), [exact, setExact] = useState(false), [seconds, setSeconds] = useState("")
  const changeAspect = (k: string) => { pickedByHand.current = true; localStorage.skAspect = k; setAspect(k) }
  const form = useRef<HTMLFormElement>(null), fileInput = useRef<HTMLInputElement>(null), hasIdeaRef = useRef(false)
  const openProject = useAttachments(START, (f) => void sendRecording(f), () => setPicking(true), { onVoice: (f) => void sendRecording(f), hasIdea: () => hasIdeaRef.current, keepsClips: true }), [picking, setPicking] = useState(false)
  const m = useTemplateInput({
    box: START, onPaste: openProject.instructions, folderPick: openProject.folderPick, rows: 3, "aria-label": $t`Idea`, placeholder: $t`Type an idea. One sentence is enough`,
    onKeyDown: (e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); form.current!.requestSubmit() } },
  })
  hasIdeaRef.current = m.hasText
  useEffect(() => {
    m.about.current!.focus({ preventScroll: true })
    void loadTemplates().then(() => {
      const usual = !d?.template && read().templates.find((x) => x.slug === localStorage.skTemplate)
      if (usual && !m.about.current?.value) m.setText(`#${usual.name} `)
    })
    // a skill or a file that is brought here goes along with the words that wait
    const words = unsent(START).text, isUsual = words.trim() === `#${read().templates.find((x) => x.slug === localStorage.skTemplate)?.name}`
    if (carry.templates) { m.setText(`#${carry.templates} ${isUsual ? "" : words}`); carry.templates = "" }
    if (carry.idea) { if (isUsual) m.setText(carry.idea); else append(START, carry.idea); carry.idea = "" }
  }, [])

  /** Somebody who went on to something else meanwhile stays there. */
  const open = (h: string) => { if (form.current) go(h) }
  const reading = useReading(START)
  const created = async (e: FormEvent) => {
    e.preventDefault()
    const clips = openProject.clips
    if (!m.hasText && !clips.length) return m.about.current!.focus()
    if (busy || reading) return
    setBusy(true)
    const length = Number(seconds), target = seconds.trim() !== "" && Number.isFinite(length) && length >= 5 && length <= 600 ? { seconds: Math.round(length) } : {}
    const options = { project: project_, skip_style: skipStyle, ...(exact ? { exact: true } : {}), ...target, [pickedByHand.current ? "aspect" : "default_aspect"]: aspect }
    try {
      const routed = await routeSkill(START, m.v.trim(), clips, options)
      if (routed === "blocked") { setBusy(false); return }
      if (routed) {
        if (unsent(START).text === m.v) m.setText("")
        setBusy(false)
        return
      }
    } catch (error) { notify((error as Error).message); setBusy(false); return }
    if (clips.length) {
      // their own footage: it goes on a timeline, and the agent works on that same timeline when it was asked something
      const files = openProject.files.map(({ name, wording }) => ({ name, wording }))
      carry.ask = m.hasText ? { text: m.v.trim(), documents: files } : null
      carry.song = openProject.music?.code ?? ""
      try {
        await editByHand({ title: clips[0]!.name.replace(/\.[^.]+$/, ""), aspect, project: project_ }, [...clips, ...openProject.ds.map((x) => x.file)])
        m.setText(""); openProject.setClips([]); openProject.patch([]); openProject.setFiles([]); openProject.setMusic(null)
      } catch { carry.ask = null; carry.song = ""; setBusy(false) }
      return
    }
    // a manual choice beats typed text, and typed text beats the frame remembered from last time
    try { const p = await call<Video>("create", { idea: m.v.trim(), mode: "together", project: project_, skip_style: skipStyle, ...(exact ? { exact: true } : {}), ...target, documents: openProject.files.map(({ name, wording }) => ({ name, wording })), ...(openProject.music ? { music_code: openProject.music.code } : {}), [pickedByHand.current ? "aspect" : "default_aspect"]: aspect }); if (openProject.ds.length) await sendPictures(p.id, openProject.ds).catch((e: Error) => { notify(e.message); giveBack(p.id, { pictures: openProject.ds }) }); if (m.about.current) rememberSpot(m.about.current); m.setText(""); openProject.patch([]); openProject.setFiles([]); openProject.setMusic(null); open("v/" + p.id) } catch { setBusy(false) }
  }
  const sendRecording = async (f?: File) => {
    if (!f || converting) return
    setConverting(true)
    try {
      const r = await fetch(`/api/record?mode=together&aspect=${aspect}&name=${encodeURIComponent(f.name)}${project_ ? `&project=${project_}` : ""}`, { method: "POST", headers: { "X-SK": "1" }, body: f }), j = await r.json()
      if (!r.ok) throw Error(serverText(j.error))
      if (openProject.ds.length) await sendPictures(j.id, openProject.ds).catch((e: Error) => { notify(e.message); giveBack(j.id, { pictures: openProject.ds }) })
      openProject.patch([]); open("v/" + j.id)
    } catch (e) { notify((e as Error).message || $t`Could not send the file`); setConverting(false) }
  }
  return (
    <div className="start center">
      <div className="top2">
        <BrandMark c="homeMark_" />
        <h1>{$t`What's the story today?`}</h1>
        <SkillReply retry={() => form.current?.requestSubmit()} box={START} />
        <form className={`ask${openProject.drop_at ? " drop_at" : ""}`} ref={form} onSubmit={created}>
          {reading && <div className="readingRequest" role="status">{$t`Reading your request`}</div>}
          {openProject.row}
          {m.o}
          <div className="row">
            {openProject.button}{openProject.musicButton}{m.button}<AspectPicker k={aspect} change={changeAspect} />
            <CellButton music={converting ? $t`Uploading recording` : $t`Use your own voice`} loading={converting} icon={<Icon n="mic" />} onClick={() => fileInput.current!.click()} />
            <input type="file" ref={fileInput} accept="audio/*,video/*" hidden onChange={(e) => { void sendRecording(e.target.files?.[0]); e.target.value = "" }} />
            <i className="spacer_" /><QuotaButton /><ModelButton />
            <CellButton music={$t`Start`} shortcut="Enter" type="submit" variant="primary" className="roundBtn_" loading={busy} disabled={busy || reading || (!m.hasText && !openProject.clips.length)} icon={<Icon n="up" />} />
          </div>
          <div className="don" aria-hidden="true">{$t`Drop clips, photos, music, text files or a folder here`}</div>
          {m.board}
        </form>
        {picking && <FootagePicker project={project_} pick={(c) => m.mention(c.name)} done={() => setPicking(false)} />}
        {!missing && needsKey && <div className="missing"><i className="cd" /><span>{$t`English videos don’t have a voice yet.`}</span><button className="sub sm" onClick={() => go("settings")}>{$t`Add a voice`}</button></div>}
        {missing && <div className="missing"><i className="cd" /><span>{$t`This computer is missing a few things needed to make videos.`}</span><button className="sub sm" onClick={() => go("settings")}>{$t`See what to install`}</button></div>}
        <StyleChip d={d} skip={skipStyle} setSkip={setSkipStyle} />
        <div className="styleRow_"><span className="styleChip_">
          <button type="button" className="stChip" aria-pressed={exact} title={$t`Use my words exactly`} onClick={() => setExact(!exact)}><Icon n="text" />{$t`Use my words exactly`}{exact && <em>{$t`on`}</em>}</button>
          <input className="sec_" type="number" inputMode="numeric" min={5} max={600} step={1} placeholder={$t`Seconds`} aria-label={$t`Target length in seconds`} title={$t`Target length in seconds, for a silent video`} value={seconds} onChange={(e) => setSeconds(e.target.value)} />
        </span></div>
        <p className="note">{$t`The agent finds sources, writes the script, records the voice and builds the visuals. Already filmed it? Drop your clips and say what to do with them.`}</p>
        <div className="ex">{EXAMPLES.map((x) => <button className="sub sm" key={x} onClick={() => { m.setText((/^#\S.*? $/.test(m.v) && !m.hasText ? m.v : "") + x); m.about.current!.focus() }}>{x}</button>)}</div>
        <FillInEntry project={project_} />
      </div>
    </div>
  )
}
