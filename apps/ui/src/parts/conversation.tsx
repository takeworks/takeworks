// Chat column: steps, messages, message box
import { routeSkill } from "@/lib/chat-skill"
import { SkillReply, useReading } from "@/parts/chat-skill"
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type FormEvent, type KeyboardEvent, type ReactNode, type RefObject } from "react"
import { WorkingGlow } from "@/components/ui/knowns/chat-composer/chat-composer"
import { TokenStream } from "@/components/ui/knowns/text-animation/token-stream"
import { serverText } from "@/lib/format"
import { useStreamingText, useWave, type StreamingText } from "@/lib/streaming-text"
import { C, animate, appear, open, N, leave, still } from "@/lib/motion"
import { changeNotes, hasTimeline, notify, fly, patch, read, work, workOn, rememberSpot, useStore } from "@/lib/store"
import { giveBack, unsent } from "@/lib/unsent"
import { deselect, readEdits, saveNow, itemName, useEdits } from "@/lib/edits"
import type { Note, Message, Video } from "@/lib/types"
import { FloatingChatHead, FloatingChatRow, RepinButton, useFloatingChat } from "./floating-chat"
import { JobList, Question, Reply } from "./agent-reply"
import { Icon } from "./icon"
import { ResultCard } from "./result-card"
import { UsedFootage } from "./used-footage"
import { stepOf, stepList, StepList } from "./step-list"
import { TemplateText, List, NoteTime } from "./common"
import { sendPictures, useAttachments } from "./attachments"
import { VoiceButton } from "./voice-button"
import { QuotaButton } from "./quota-button"
import { ModelButton } from "./model-button"
import { Stuck } from "./stuck"
import { Permission } from "./permission"
import { CellButton } from "./cell-button"
import { ComposerHeight } from "./composer-height"
import { FootagePicker } from "./footage"
import { addClips, clipNames } from "@/lib/footage"
import { useTemplateInput } from "./template-editor"
import { LearnCard } from "./learn-card"
import { RememberCard } from "./remember-card"
import { FillInPanel } from "./fill-in-form"
import { $t } from "@/lib/i18n"

// Flying bubble: from the exact spot of the text in the input box up to its place in the conversation. The copy flies on the outermost layer because the scroll frame clips the edges.
function bubble(e: HTMLElement) {
  const b = fly.started
  fly.started = null
  if (!b || Date.now() - b.at > 4000 || still()) return appear(e)
  requestAnimationFrame(() => {
    const r = e.getBoundingClientRect(), c = e.cloneNode(true) as HTMLElement
    c.style.cssText = `position:fixed;z-index:25;margin:0;max-width:none;pointer-events:none;left:${r.left}px;top:${r.top}px;width:${r.width}px`
    c.ariaHidden = "true"
    document.body.append(c)
    animate(e, [{ opacity: 0 }, { opacity: 0 }], { duration: N.glide })
    animate(c, [{ backgroundColor: "transparent" }, { backgroundColor: getComputedStyle(e).backgroundColor }])
    const a = animate(c, [{ transform: `translate(${b.x - r.left - 15}px,${b.y - r.top - 9}px)` }, { transform: "none" }], { duration: N.glide, easing: C.glide, fill: "both" })
    if (a) a.onfinish = a.oncancel = () => c.remove(); else c.remove()
  })
}

/** Stick to the bottom only when the user is at the bottom. If they scroll up to read, leave it alone and show the Latest button. */
function useStickBottom(fl: RefObject<HTMLDivElement | null>) {
  const peak_at = useRef(true), oldY = useRef(0), [farFromBottom, setFar] = useState(false)
  const far = () => { const f = fl.current!; return f.scrollHeight - f.scrollTop - f.clientHeight }
  const cap = () => setFar(!peak_at.current && far() > 120)
  const bottom = useCallback(() => {
    const t = performance.now(), b = () => { if (!peak_at.current || !fl.current) return; fl.current.scrollTop = 1e6; if (performance.now() - t < N.glide + 40 && !still()) requestAnimationFrame(b) }
    b()
  }, [])
  useEffect(() => {
    const f = fl.current!, scrollBox = () => { if (far() < 24) peak_at.current = true; else if (f.scrollTop < oldY.current - 1) peak_at.current = false; oldY.current = f.scrollTop; cap() }
    f.addEventListener("scroll", scrollBox, { passive: true })
    const clear = new ResizeObserver(() => { if (peak_at.current) f.scrollTop = 1e6; oldY.current = f.scrollTop })
    clear.observe(f)
    for (const e of f.children) clear.observe(e) // text that grows longer after fonts load or more is expanded must still stick to the bottom
    return () => { f.removeEventListener("scroll", scrollBox); clear.disconnect() }
  }, [])
  const drawBottom = () => {
    peak_at.current = true; cap()
    if (still()) return bottom()
    const f = fl.current!, y0 = f.scrollTop, t0 = performance.now(), b = () => {
      const k = Math.min(1, (performance.now() - t0) / N.glide)
      if (k < 1 && !peak_at.current) return
      f.scrollTop = y0 + (f.scrollHeight - f.clientHeight - y0) * (1 - (1 - k) ** 4)
      if (k < 1) requestAnimationFrame(b)
    }
    for (const x of ["wheel", "touchstart"]) f.addEventListener(x, () => { peak_at.current = far() < 24 }, { passive: true, once: true })
    b()
  }
  return { peak_at, day: bottom, cap, drawBottom, farFromBottom }
}

/** L, i: the whole conversation and this message's position, to know where the turn starts and whether the question has been answered. */
function MessageBubble({ L, i, p, ref }: { L: Message[]; i: number; p: Video; ref?: React.Ref<HTMLElement> }) {
  const m = L[i]
  if (!m.me) {
    const tr = L[i - 1], head = !tr || !!tr.me || (tr.agent ?? "") !== (m.agent ?? ""), after = L.slice(i + 1).find((x) => x.me), last = p.waiting === "script" && !L.slice(i + 1).some((x) => x.ai || x.me)
    return m.ask || last ? <Question m={m} head={head} current={last && !p.running} answered={after?.text} ref={ref} /> : <Reply m={m} head={head} next={i === L.length - 1 && !p.running} ref={ref} />
  }
  return (
    <div className="me" ref={ref as React.Ref<HTMLDivElement>}>
      {!!m.pictures?.length && <div className="anht">{m.pictures.map((a) => <img key={a.f} src={`/p/${p.id}/web/${a.f}`} width={a.w} height={a.h} alt={a.name} loading="lazy" />)}</div>}
      {m.notes?.length ? <ul>{m.notes.map((n, i) => <li key={i}><NoteTime n={n} />{n.text}</li>)}{m.text && <li>{m.text}</li>}</ul> : <TemplateText t={m.text} name={m.templates?.flatMap((x) => [x.name, x.slug, read().templates.find((y) => y.slug === x.slug)?.name ?? x.slug])} mentions={m.text.includes("@") ? [...(m.mentions ?? []).map((x) => x.name), ...(m.mentions ? read().projectList.map((x) => x.name) : []), ...clipNames()] : undefined} />}
      {!!m.files?.length && <small className="tlk_"><Icon n="file" />{m.files.map((x) => x.split("/").pop()).join(", ")}</small>}
      {!!m.waiting && <small className="dim">{p.running ? $t`Reaches the agent after this step` : $t`Not sent yet. Press Try again or send another message`}</small>}
    </div>
  )
}
function Writing({ c, scrollBox }: { c: StreamingText; scrollBox: () => void }) {
  const s = useWave(c)
  useLayoutEffect(scrollBox, [s])
  return <div className="waveform" aria-live="polite" hidden={!s.wording}><TokenStream text={s.wording} simulate={false} streaming={s.writing} /></div>
}

/** bar: the part above the input box (the agent asking, or an edit waiting to be accepted). toward: whichever note is hovered, its pin lights up. */
export function Conversation(props: { p: Video; bar: ReactNode; toward: (k: string | null) => void; /** currently floating over the image in Studio */ story: boolean; /** the current second and the center of the selected item */ time?: () => Pick<Note, "a" | "x" | "y" | "at">; about?: About }) {
  if (props.p.fill_in_skill && props.p.by_hand) return <FillInPanel p={props.p} />
  return <AgentConversation {...props} />
}

/** What is selected on the timeline. A message is about it, so the agent does not have to guess. */
export interface About { name: string; note: () => Note | null; clear: () => void }

function AgentConversation({ p, bar, toward, story, time, about }: { p: Video; bar: ReactNode; toward: (k: string | null) => void; story: boolean; time?: () => Pick<Note, "a" | "x" | "y" | "at">; about?: About }) {
  const byHand = hasTimeline(p) // nobody had an idea for it, and it has no steps
  const cs = useRef<HTMLElement>(null), cn = useFloatingChat(cs, story, !!p.request || p.waiting === "script"), pickedItem = useEdits((s) => s.item)
  const open_ = useStore((s) => s.open), notes = useStore((s) => s.notes), fl = useRef<HTMLDivElement>(null), form = useRef<HTMLFormElement>(null), me = useRef<HTMLDivElement>(null)
  const wording = useStreamingText(p.id), cutNow = useStickBottom(fl), head = useRef(true)
  // if a step is opened to read, don't scroll down to the bottom
  const oldOpen = useRef(open_)
  if (oldOpen.current !== open_) { oldOpen.current = open_; cutNow.peak_at.current = false }
  useLayoutEffect(() => {
    if (head.current) { head.current = false; fl.current!.scrollTop = 1e6; requestAnimationFrame(() => { if (fl.current && cutNow.peak_at.current) fl.current.scrollTop = 1e6 }); if (fly.started) me.current && bubble(me.current) } else cutNow.day()
    cutNow.cap()
  }, [p, open_])
  const scrollBox = useCallback(() => { if (cutNow.peak_at.current) requestAnimationFrame(() => { if (cutNow.peak_at.current && fl.current) fl.current.scrollTop = 1e6 }) }, [])
  const writing = <Writing c={wording} scrollBox={scrollBox} />

  // ---- message box
  const hs = useRef({ i: -1, wording: "" })
  const shortcut = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); return form.current!.requestSubmit() }
    // up arrow: recall sent messages, newest first
    if ((e.key !== "ArrowUp" && e.key !== "ArrowDown") || e.shiftKey || e.altKey || e.metaKey || (m.v && (hs.current.i < 0 || m.v !== hs.current.wording))) return
    const L = [p.idea_shown || p.idea, ...p.messages.filter((x) => x.me && x.text).map((x) => x.text)].reverse(), i = hs.current.i + (e.key === "ArrowUp" ? 1 : -1)
    if (i < -1 || i >= L.length) return
    e.preventDefault()
    hs.current = { i, wording: L[i] ?? "" }
    m.setText(hs.current.wording)
    m.about.current!.setSelectionRange(1e4, 1e4)
  }
  const [picking, setPicking] = useState(false), openProject = useAttachments(p.id, (_, F) => void addClips(F, `video:${p.id}`).then((L) => L.length === 1 && m.mention(L[0].name)), () => setPicking(true), { keepsClips: true }), sending = useRef(false)
  const m = useTemplateInput({
    box: p.id, onPaste: openProject.instructions, folderPick: openProject.folderPick, pictureOnly: p.recorded, rows: 2, "aria-label": $t`Message the agent`, onKeyDown: shortcut,
    placeholder: notes.length ? $t`Add a message, or just send your notes` : p.waiting ? $t`Answer the agent` : p.running ? $t`The agent is working. You can still message it` : p.review ? $t`Sending a message keeps the new version` : byHand ? $t`What should change? Example: put the photo after the first clip` : $t`What should change? Example: make the cat bigger in the first scene`,
  })
  const reading = useReading(p.id)
  const flush = async (e: FormEvent) => {
    e.preventDefault()
    const item = readEdits().item, picked = about?.note(), A = openProject.ds, FILES = openProject.files, MUSIC = openProject.music
    let text = m.v.trim()
    // if an item on the image is selected, send that spot along, so the agent does not have to guess
    const g: Note[] = item && text && time ? [...notes, { ...time(), text: itemName(item), item: item.p ? `${item.g}${item.l ? "." + item.l.split(" ").join(".") : ""}, ${item.p.join(" > ")}` : undefined }] : text && picked ? [...notes, picked] : notes
    if (sending.current || reading) return
    const clips = openProject.clips
    sending.current = true
    try {
      const routed = await routeSkill(p.id, text, clips, { project: p.project, aspect: p.aspect })
      if (routed === "blocked") { cutNow.peak_at.current = true; scrollBox(); return }
      if (routed) {
        if (unsent(p.id).text === m.v) m.setText("")
        cutNow.peak_at.current = true
        scrollBox()
        return
      }
      if (clips.length) {
        const added = await addClips(clips, `video:${p.id}`)
        openProject.setClips((unsent(p.id).clips ?? []).filter(f => !clips.includes(f)))
        if (!text) {
          if (added.length === 1) m.mention(added[0].name)
          return
        }
        if (!added.length) return
        text += added.map(c => " @" + c.name).join("")
      }
    } catch (error) { notify((error as Error).message); return } finally { sending.current = false }
    if (!text && !g.length && !A.length && !FILES.length && !MUSIC) return m.about.current!.focus()
    if (MUSIC && !text && !g.length && !A.length && !FILES.length) {
      openProject.setMusic(null)
      if (await workOn(p.id, "music", { code: MUSIC.code })) return void (fl.current && cutNow.day())
      giveBack(p.id, { music: MUSIC })
      return
    }
    let picture: string[] = []
    if (A.length) {
      sending.current = true
      try { picture = (await sendPictures(p.id, A)).map((x) => x.f) } catch (e) { notify((e as Error).message); return } finally { sending.current = false }
      openProject.patch([])
    }
    // it goes to this video, also when another one was opened meanwhile. What was written since stays in the box
    const now = unsent(p.id), isHere = () => read().id === p.id
    if (m.about.current) rememberSpot(m.about.current)
    m.setText(now.text.startsWith(m.v) ? now.text.slice(m.v.length).trimStart() : now.text); openProject.setFiles(now.files.filter((x) => !FILES.includes(x))); openProject.setMusic(null)
    changeNotes(p.id, (L) => L.filter((n) => !notes.includes(n))); if (isHere()) deselect()
    await saveNow()
    hs.current.i = -1; cutNow.peak_at.current = true
    if (await workOn(p.id, "message", { text, notes: g.flatMap(({ parts, ...n }) => (parts ? parts.map((x) => ({ ...x, text: n.text })) : n)), pictures: picture, documents: FILES.map(({ name, wording }) => ({ name, wording })), ...(MUSIC ? { music_code: MUSIC.code } : {}) })) return void (fl.current && cutNow.day())
    fly.started = null
    giveBack(p.id, { text, pictures: A, files: FILES, music: MUSIC }); changeNotes(p.id, (L) => [...notes, ...L])
  }
  const hasSent = !!openProject.clips.length || !!m.v.trim() || !!notes.length || !!openProject.ds.length || !!openProject.files.length || !!openProject.music
  const stopButton = useRef<HTMLButtonElement>(null)
  useLayoutEffect(() => { if (!head.current && p.running) animate(stopButton.current, [{ opacity: 0, scale: 0.92 }, { opacity: 1, scale: 1 }]) }, [p.running])
  const stuck = !byHand && !p.running && !p.waiting && stepList(p).some(([k]) => { const s = stepOf(p, k).st; return s === "stopped" || (k !== "export" && s !== "done") })
  // The running action always shows under the last message. The steps panel is at the top of the conversation, and once there are messages it scrolls out of view.
  const remember = p.messages.findLast((x) => x.me && !!x.remember && (x.remember.st === "ask" || !!x.remember.waiting))
  const tail = !!p.current && p.messages.length > 0, bRunning = p.current ? p.steps[p.current] : null
  const editJob = useMemo(() => (p.editing ? [{ name: "", started: p.editing.started, jobs: p.editing.jobs }] : tail ? [{ name: stepList(p).find(([k]) => k === (p.current === "transcribe" ? "script" : p.current))?.[1] ?? "", started: bRunning?.started, jobs: bRunning?.jobs }] : []), [p.editing, tail, p.current, bRunning])

  return (
    <section className="center th" aria-label="Agent" ref={cs} data-mochat={story && cn.open ? "" : undefined} style={story ? cn.kind : undefined}>
      {story ? <FloatingChatHead cn={cn} p={p} /> : <RepinButton cn={cn} />}
      <header className="dt"><b>{$t`Chat`}</b><span className="r tt">{p.running ? $t`working` : $t`${p.messages.length} message(s)`}</span></header>
      <div className="flow" ref={fl}>
        {!byHand && <div className="me" ref={me}><TemplateText t={p.idea_shown || p.idea} name={p.first_templates} mentions={(p.idea_shown || p.idea).includes("@") ? [...(p.mentions ?? []).map((x) => x.name), ...(p.mentions ? read().projectList.map((x) => x.name) : []), ...clipNames()] : undefined} />{!!p.documents?.length && !p.messages.some((x) => x.files) && <small className="tlk_"><Icon n="file" />{p.documents.map((x) => x.split("/").pop()).join(", ")}</small>}</div>}
        {!byHand && <StepList p={p} joinText={tail ? null : writing} />}
        {byHand && !p.messages.length && <p className="heNone">{$t`Say what should change. The agent edits the same timeline as you, and every change can be undone.`}</p>}
        <div className="errors">
          {p.error ? <Stuck p={p} />
            : stuck && <button className="primary sm" onClick={() => work("next")}>{$t`Continue|work`}</button>}
        </div>
        <div className="msgs"><List ds={p.messages} lock={(_, i) => i} mentions={(e) => (e.matches(".me") ? bubble(e) : open(e))}>{(_, i) => <MessageBubble L={p.messages} i={i} p={p} />}</List>{remember && <RememberCard key={remember.t} m={remember} p={p} />}{!byHand && remember?.remember?.st !== "ask" && <LearnCard p={p} />}</div>
        <List ds={editJob} lock={() => "edit"}>{(s) => <div className="tl_"><JobList started={s.started} jobs={s.jobs ?? []} name={s.name} /></div>}</List>
        <ResultCard p={p} />
        {!byHand && <UsedFootage p={p} />}
        <Permission p={p} />
        <SkillReply retry={() => form.current?.requestSubmit()} box={p.id} scroll={scrollBox} />
        <div className="floating">{(p.editing || !p.current || tail) && writing}</div>
      </div>
      <form className={`ask cmp${openProject.drop_at ? " drop_at" : ""}`} ref={form} onSubmit={flush}>
        <WorkingGlow on={p.running} />
        <ComposerHeight />
        {bar}
        {story && !cn.open && <FloatingChatRow p={p} open={cn.openUp} />}
        {pickedItem && <div className="cnm_"><Icon n="only" /><span>{itemName(pickedItem)}</span><button type="button" aria-label={$t`Clear`} onClick={deselect}><Icon n="x" /></button></div>}
        {!pickedItem && about && <div className="cnm_"><Icon n="cut" /><span>{about.name}</span><button type="button" aria-label={$t`Clear`} onClick={about.clear}><Icon n="x" /></button></div>}
        <div className="nts" onPointerOver={(e) => toward((e.target as Element).closest<HTMLElement>(".nt")?.dataset.n ?? null)} onPointerLeave={() => toward(null)} onFocus={(e) => toward(e.target.closest<HTMLElement>(".nt")?.dataset.n ?? null)}>
          <List ds={notes} lock={(n) => n.k!} go={leave}>
            {(n, i) => <div className="nt" data-n={n.k}><i>{i + 1}</i><span><NoteTime n={n} />{n.text}</span><button type="button" aria-label={$t`Remove note ${i + 1}`} onClick={() => patch({ notes: read().notes.filter((x) => x.k !== n.k) })}><Icon n="x" /></button></div>}
          </List>
        </div>
        {reading && <div className="readingRequest" role="status">{$t`Reading your request`}</div>}
        {openProject.row}
        {m.o}
        <div className="row">
          {openProject.button}{openProject.musicButton}{m.button}<VoiceButton p={p} /><i className="spacer_" />
          <QuotaButton video={p.id} running={p.running} /><ModelButton lock={p.running} />
          {p.running && <CellButton music={$t`Stop agent`} id="stp" ref={stopButton} variant={hasSent ? "secondary" : "primary"} className="roundBtn_" icon={<Icon n="stop" />} onClick={() => work("stop")} />}
          {(!p.running || hasSent) && <CellButton music={$t`Send`} shortcut="Enter" id="snd" type="submit" variant="primary" className="roundBtn_" icon={<Icon n="up" />} loading={reading} disabled={reading || !hasSent} />}
        </div>
        <button type="button" className={`mn sub sm${cutNow.farFromBottom ? " shown" : ""}`} inert={!cutNow.farFromBottom} onClick={cutNow.drawBottom}><Icon n="down" />{$t`Latest`}</button>
        <div className="don" aria-hidden="true">{$t`Drop photos, music, text files or a folder here`}</div>
        {m.board}
        {picking && <FootagePicker video={p.id} project={p.project} pick={(c) => m.mention(c.name)} done={() => setPicking(false)} />}
      </form>
    </section>
  )
}
