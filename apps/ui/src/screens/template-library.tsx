import { useEffect, useLayoutEffect, useMemo, useRef, useState, type DragEvent, type FormEvent, type Ref } from "react"
import { createPortal } from "react-dom"
import { Menu } from "@/components/ui/knowns/menu"
import { SegmentedControl } from "@/components/ui/knowns/segmented-control"
import { Spinner } from "@/components/ui/knowns/spinner"
import { mmss } from "@/lib/format"
import { leave } from "@/lib/motion"
import { stopLearning, learnFile, learnLink, learnVideo, drawDemo, viewLearning } from "@/lib/learn-template"
import { notify, patch, useTemplate, useFillInTemplate, call, loadTemplates, useStore } from "@/lib/store"
import type { TemplateJob, Template } from "@/lib/types"
import { aspectStyle } from "@/lib/aspect"
import { templateType, shownTemplates } from "@/lib/templates"
import { TemplatePicture } from "@/parts/template-picture"
import { Icon } from "@/parts/icon"
import { List } from "@/parts/common"
import { useBox } from "@/parts/use-box"
import { TemplateEditor } from "@/parts/template-editor"
import { ShareState, ShareTemplate } from "@/parts/share-template"
import { lookAtCommunity, refreshTemplates, useCommunity } from "@/lib/community"
import { $t, translate, decimals } from "@/lib/i18n"

type Tab = "own" | "built" | "shared"
const whole = (s: string) => s.normalize("NFD").replace(/[\u0300-\u036f]/g, "").replace(/đ/gi, "d").toLowerCase()

export function TemplateLibrary() {
  const COLORS = useStore((s) => s.templates), tab = useStore((s) => s.templateTab), view = useStore((s) => s.openTemplate), learned = useStore((s) => s.learned), [draft, setDraft] = useState<{ m?: Template } | null>(null), [learnOpen, setLearnOpen] = useState(false), [q, setQ] = useState(""), [type, setType] = useState("ended")
  const community = useCommunity()?.open, pictured = (L: Template[]) => L.sort((a, b) => +!!b.pictures?.length - +!!a.pictures?.length)
  const own = useMemo(() => COLORS.filter((m) => m.own), [COLORS]), built = useMemo(() => pictured(COLORS.filter((m) => m.built_in)), [COLORS]), shared = useMemo(() => pictured(COLORS.filter((m) => !m.own && m.author)), [COLORS])
  const TABS: [Tab, string, Template[]][] = [["own", $t`Yours`, own], ["built", $t`Built-in`, built], ...(community ? [["shared", $t`Community`, shared] as [Tab, string, Template[]]] : [])]
  const ownerOf = tab === "own", SIZE = TABS.find(([v]) => v === tab)?.[2] ?? built, learning = ownerOf && learned?.type === "learn" && learned.st !== "done" ? learned : null, m = COLORS.find((x) => x.slug === view), origin = useRef<HTMLDivElement>(null), scrollBox = useRef(0), justSeen = useRef("")
  const L = useMemo(() => { const k = whole(q.trim()); return SIZE.filter((m) => (type === "ended" || (type === "narration" ? m.story : type === "captions" ? m.captions : type === "rules" ? m.rules : m.look)) && (!k || whole([m.name, m.description, ...(m.ref ?? []).flatMap((r) => [r.name, r.channel, r.story])].join(" ")).includes(k))) }, [SIZE, q, type])
  useEffect(() => { void loadTemplates().then(() => lookAtCommunity()).then((c) => (c.open ? refreshTemplates() : undefined)).catch(() => {}); void viewLearning(); return () => patch({ openTemplate: null }) }, [])
  const open = (s: string) => { scrollBox.current = origin.current?.scrollTop ?? 0; justSeen.current = s; patch({ openTemplate: s }) }
  useLayoutEffect(() => {  // entering the template page starts at the top, going back returns to the exact card just clicked
    const M = origin.current; if (!M) return
    M.scrollTop = m ? 0 : scrollBox.current
    if (!m && justSeen.current) { origin.current!.querySelector<HTMLElement>(`[data-templates="${CSS.escape(justSeen.current)}"]`)?.focus({ preventScroll: true }); justSeen.current = "" }
  }, [!!m])
  const composerBox = draft && <TemplateEditor m={draft.m} done={(x) => { setDraft(null); if (x && !draft.m) patch({ templateTab: "own" }) }} />
  if (m) return <div className="start center store" ref={origin}><Detail key={m.slug} m={m} done={() => patch({ openTemplate: null })} edit={() => setDraft({ m })} open={(s) => { justSeen.current = s; scrollBox.current = 0; patch({ templateTab: "own", openTemplate: s }) }} />{composerBox}</div>
  const addFolder = async () => {
    try { const j = await call<{ cancelled?: true; slug: string; ds: Template[] }>("templates", { add: true }); if (j.cancelled) return; patch({ templates: shownTemplates(j.ds), templateTab: "own", openTemplate: j.slug }); notify($t`Added to Yours`) } catch { /* already told */ }
  }
  const changeTab = (v: Tab) => { scrollBox.current = 0; patch({ templateTab: v }) }
  return (
    <div className="start center store" ref={origin}>
      <header>
        <div><h1>{$t`Skills`}</h1><p>{$t`A skill teaches the agent one thing: a way to tell, a visual style, a caption look or a rule. Type # in any box to use one.`}</p></div>
        <Menu aria-label={$t`New skill|action`} align="end" width={280} onSelect={(i) => (i.id === "learn" ? setLearnOpen(true) : i.id === "folder" ? void addFolder() : setDraft({}))} items={[{ id: "writing", label: $t`Write your own`, description: $t`Describe a story, style or captions`, icon: <Icon n="but" /> }, { id: "learn", label: $t`Learn from your video`, description: $t`A video in the app, a file or a link`, icon: <Icon n="shortcut" />, disabled: learned?.st === "running" }, { id: "folder", label: $t`Add from a folder`, description: $t`A skill someone sent you`, icon: <Icon n="file" /> }]}
          trigger={<button className="sub"><Icon n="plus" />{$t`New skill|action`}</button>} />
      </header>
      <div className="tab_" role="tablist" aria-label={$t`Skill type`} onKeyDown={(e) => { if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return; e.preventDefault(); const at = TABS.findIndex(([v]) => v === tab), v = TABS[(at + (e.key === "ArrowRight" ? 1 : TABS.length - 1)) % TABS.length]![0]; changeTab(v); e.currentTarget.querySelector<HTMLElement>(`#tab-${v}`)?.focus() }}>
        {TABS.map(([v, name, { length: n }]) => <button key={v} id={`tab-${v}`} role="tab" aria-selected={tab === v} aria-controls="skill-list" tabIndex={tab === v ? 0 : -1} onClick={() => changeTab(v)}>{name}{n > 0 && <small>{n}</small>}</button>)}
      </div>
      {SIZE.length > 0 && <div className="filterBar_">
        <label><Icon n="find" /><input type="search" value={q} onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => { if (e.key === "Escape" && q) { e.stopPropagation(); setQ("") } }} placeholder={$t`Search skills`} aria-label={$t`Search skills`} autoComplete="off" spellCheck={false} /></label>
        <SegmentedControl size="sm" aria-label={$t`Filter by type`} value={type} onValueChange={setType} options={[{ value: "ended", label: $t`All types` }, { value: "narration", label: $t`Story` }, { value: "visuals", label: $t`Style` }, { value: "captions", label: $t`Captions` }, { value: "rules", label: $t`Rule` }]} />
      </div>}
      <section id="skill-list" role="tabpanel" aria-labelledby={`tab-${tab}`}>
        {L.length || learning ? <div className="lmk" key={tab}>{learning && <LearnCard h={learning} />}<List ds={L} lock={(x) => x.slug} go={leave}>{(x) => <TemplateCard m={x} open={() => open(x.slug)} />}</List></div>
          : SIZE.length ? <p className="emptyNote_">{$t`No skills match.`} <button className="textLink_" onClick={() => { setQ(""); setType("ended") }}>{$t`Clear filters`}</button></p>
          : tab === "shared" ? <p className="emptyNote_">{$t`Nothing is shared yet. Open one of your skills and choose Share.`}</p>
          : <p className="emptyNote_">{$t`No skills yet. Press New skill, or open a finished video and choose Save as skill.`} <button className="textLink_" onClick={() => changeTab("built")}>{$t`Browse Built-in`}</button></p>}
      </section>
      {composerBox}
      {learnOpen && <LearnFromVideo done={(running) => { setLearnOpen(false); if (running) { setQ(""); setType("ended"); changeTab("own") } }} />}
    </div>
  )
}

const LINK = /https:\/\/\S+/
/** Paste a link or drop a video file: the app learns how it is made, then writes it up as a template. */
function LearnFromVideo({ done }: { done: (running: boolean) => void }) {
  const { d, exit, ruler } = useBox(() => done(false)), [v, setV] = useState(""), [script, setError] = useState(""), [busy, setBusy] = useState(false), [above, setAbove] = useState(false), o = useRef<HTMLInputElement>(null), DS = useStore((s) => s.ds).filter((x) => x.mp4 && !x.running)
  const send = async (f: () => Promise<TemplateJob | null>) => {
    if (busy) return
    setError(""); setBusy(true)
    try { await f(); exit(() => done(true)) } catch (e) { setError((e as Error).message); setBusy(false) }
  }
  const submit0 = (e: FormEvent) => { e.preventDefault(); const u = LINK.exec(v)?.[0]; if (u) void send(() => learnLink(u)); else setError($t`Paste a link to one YouTube video, TikTok or Instagram Reel`) }
  const drop_at = (e: DragEvent) => { e.preventDefault(); setAbove(false); const f = e.dataTransfer.files[0], u = LINK.exec(e.dataTransfer.getData("text/uri-list") || e.dataTransfer.getData("text/plain"))?.[0]; if (f) void send(() => learnFile(f)); else if (u) void send(() => learnLink(u)) }
  return createPortal(
    <dialog className="sm_ hvd_" {...ruler} ref={d} aria-label={$t`Learn from your video`} data-above={above || undefined} onDragOver={(e) => { e.preventDefault(); setAbove(true) }} onDragLeave={(e) => { if (!e.currentTarget.contains(e.relatedTarget as Node)) setAbove(false) }} onDrop={drop_at}>
      <form onSubmit={submit0}>
        <h2>{$t`Learn from your video`}</h2>
        <p>{$t`Pick a video you're happy with. The app learns its pacing, story, type and layout, so your next videos can match it.`}</p>
        {DS.length > 0 && <div className="cv_" role="group" aria-label={$t`Your videos`}>{DS.map((x) => <button type="button" key={x.id} disabled={busy} onClick={() => void send(() => learnVideo(x.id))} title={x.name}><i style={aspectStyle(x)}>{x.picture && <img src={`/p/${x.id}/shots/${x.picture}?${x.version}`} alt="" loading="lazy" />}</i><b>{x.name}</b></button>)}</div>}
        <label>{$t`Or paste a link`}<input value={v} onChange={(e) => { setV(e.target.value); setError("") }} placeholder={above ? $t`Drop it here` : $t`Paste a Reel, TikTok or YouTube link`} autoComplete="off" spellCheck={false} aria-invalid={!!script || undefined} /></label>
        <div className="err" role="alert" hidden={!script}>{script}</div>
        <input ref={o} type="file" accept="video/*,.mkv" hidden onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ""; if (f) void send(() => learnFile(f)) }} />
        <footer><button type="button" className="gh" disabled={busy} onClick={() => o.current!.click()}><Icon n="shortcut" />{$t`Choose file`}</button><i /><button type="button" className="gh cancelled" onClick={() => exit()}>{$t`Cancel`}</button><button className="primary" disabled={busy || !v.trim()}>{busy ? $t`Sending` : $t`Learn it`}</button></footer>
      </form>
    </dialog>, document.body)
}

function LearnCard({ h }: { h: TemplateJob }) {
  return <div className="tmk learning_" role="status"><span className="cardPictures_"><span>{h.st === "failed" ? <Icon n="x" /> : <Spinner />}{h.st === "failed" ? $t`Couldn’t learn it` : translate(h.job)}</span></span><b>{$t`New skill`}</b><p className={h.st === "failed" ? "errorText_" : ""}>{h.st === "failed" ? translate(h.error) : $t`Usually takes about a minute. You can keep working.`}</p><small><span /><button className="gh sm" onClick={stopLearning}>{h.st === "failed" ? $t`Close` : $t`Stop`}</button></small></div>
}

/** Strip of the template's frames, placed side by side so you can see how the video flows. The aspect ratio comes from the image itself. */
function Strip({ m, A, ended }: { m: Template; A: string[]; /** show all, not just the first three frames */ ended?: boolean }) {
  const [ti, setRatio] = useState(9 / 16), kind = ti > 1.15 ? "landscape" : ti > .87 ? "square" : "read", L = ended ? A : kind === "landscape" ? A.slice(0, A.length > 3 ? 4 : 1) : A.length > 3 ? [0, 2, 4].flatMap((k) => A[k] ?? []) : A
  if (!A.length) return <span className="cardPictures_ loneCard_"><span className="kh"><TemplatePicture m={m} /></span></span>
  return <span className="cardPictures_" data-kind={kind} data-n={L.length}>{L.map((a, k) => <img key={a} src={a} alt="" style={{ aspectRatio: ti }} onLoad={k ? undefined : (e) => { const i = e.currentTarget; if (i.naturalHeight) setRatio(i.naturalWidth / i.naturalHeight) }} />)}</span>
}

const author = (m: Template) => (!m.own ? m.author || "TakeWorks" : m.ref?.[0] ? [m.ref[0].channel, m.ref[0].story].filter(Boolean).join(" · ") || $t`Your file` : m.from_video ? $t`Saved from “${m.from_video}”` : $t`Written by you`)

function TemplateCard({ m, open, ref }: { m: Template; open: () => void; ref?: Ref<HTMLElement> }) {
  const demo = !!m.pictures?.length
  return (
    <button className="tmk" data-templates={m.slug} ref={ref as Ref<HTMLButtonElement>} onClick={open}>
      <Strip m={m} A={(demo ? m.pictures : !m.own ? [] : m.ref_frames) ?? []} />
      {!demo && !!m.ref_frames?.length && <em>{$t`Reference|video`}</em>}
      <b>{m.name}</b><p>{m.description}</p><small><span>{author(m)}</span><i>{templateType(m)}</i></small>
    </button>
  )
}

function Detail({ m, done, edit, open }: { m: Template; done: () => void; edit: () => void; open: (slug: string) => void }) {
  const canShare = useCommunity()?.open, [sharing, setSharing] = useState(false), [ask, setAsk] = useState(false), [busy, setBusy] = useState(false), learned = useStore((s) => s.learned), draw = learned?.type === "demo" && learned.slug === m.slug ? learned : null, h = useRef<HTMLHeadingElement>(null)
  const hasDemo = !!m.pictures?.length, hasRef = !!m.ref_frames?.length, [ref_, setRef] = useState(!hasDemo), viewRef = hasRef && (ref_ || !hasDemo)
  useEffect(() => { if (hasDemo) setRef(false) }, [hasDemo])
  useEffect(() => {
    h.current?.focus({ preventScroll: true })
    const shortcut = (e: KeyboardEvent) => { if (e.key === "Escape" && !e.defaultPrevented && !document.querySelector("dialog[open],[role=menu],[role=listbox]")) done() }
    addEventListener("keydown", shortcut); return () => removeEventListener("keydown", shortcut)
  }, [])
  const remove = async () => {
    try { const j = await call<{ ds: Template[] }>("templates", { slug: m.slug, remove: true }); done(); patch({ templates: shownTemplates(j.ds) }); notify($t`Deleted skill ${m.name}`) } catch { setAsk(false) }
  }
  const copy = async () => {
    if (busy) return
    setBusy(true)
    try { const j = await call<{ slug: string; ds: Template[] }>("templates", { copy: m.slug }); patch({ templates: shownTemplates(j.ds) }); open(j.slug); notify($t`Saved to Yours. You can edit it now`) } catch { setBusy(false) }
  }
  const save = async () => {
    try { const j = await call<{ cancelled?: true; path: string }>("templates", { slug: m.slug, save: true }); if (!j.cancelled) notify($t`Saved to ${j.path}`) } catch { /* already told */ }
  }
  return (
    <article className="ctm">
      <header><div><h1 ref={h} tabIndex={-1}>{m.name}</h1><p>{m.description}</p></div><button className="gh x_" aria-label={$t`Close`} data-tip={$t`Close`} onClick={done}><Icon n="x" /></button></header>
      <div className="xt_">
        <Strip key={viewRef ? "r" : "d"} m={m} A={(viewRef ? m.ref_frames : m.pictures) ?? []} ended />
        {hasDemo && hasRef && <SegmentedControl size="sm" aria-label={$t`Skill pictures`} options={[{ value: "demo", label: $t`Demo` }, { value: "ref", label: $t`Reference` }]} value={viewRef ? "ref" : "demo"} onValueChange={(v) => setRef(v === "ref")} />}
        {m.own && !hasDemo && (draw?.st === "running" ? <p className="demoNote_" role="status"><Spinner />{translate(draw.job) || $t`Drawing the demo`}<button className="gh sm" onClick={stopLearning}>{$t`Stop`}</button></p>
          : <button className="sub sm" disabled={learned?.st === "running"} data-tip={$t`The agent draws three scenes in this style, about 3 minutes`} onClick={() => { void drawDemo(m.slug).catch((e: Error) => notify(e.message)) }}><Icon n="but" />{$t`Draw demo frames`}</button>)}
        {draw?.st === "failed" && <small className="errorText_" role="alert">{translate(draw.error)}</small>}
      </div>
      {m.own && <ShareState slug={m.slug} />}
      {!!m.ref?.length && <div className="sourceList_">{m.ref.map((r) => { const wording = <><Icon n={r.url ? "link" : "file"} /><span><b>{r.name || r.url || $t`Your file`}</b><small>{[r.channel, r.story, mmss(r.duration), r.scenes > 1 ? $t`About ${r.scenes} shots, usually ${decimals(r.pace)}s each` : $t`One continuous shot, no cuts`, r.learned < r.duration - 1 && $t`first ${Math.round(r.learned)}s studied`].filter(Boolean).join(" · ")}</small></span></>; return /^https:/.test(r.url) ? <a key={r.url} href={r.url} target="_blank" rel="noreferrer noopener">{wording}<Icon n="out" /></a> : <div key={r.name}>{wording}</div> })}</div>}
      {!!m.needs?.length && <section><h2>{$t`You’ll need`}</h2><ul>{m.needs.map((c) => <li key={c}>{c}</li>)}</ul></section>}
      {m.story && <section><h2>{$t`Story`}</h2><p>{m.story}</p></section>}
      {m.look && <section><h2>{$t`Style`}</h2>{!!m.palette?.length && <div className="bm" role="img" aria-label={$t`Skill colors`}>{m.palette.map((c) => <i key={c} style={{ background: c }} />)}</div>}<p>{m.look}</p></section>}
      {m.captions && <section><h2>{$t`Captions`}</h2><p>{m.captions}</p></section>}
      {m.rules && <section><h2>{$t`Rule`}</h2><p>{m.rules}</p></section>}
      <footer>
        <span>{ask ? $t`Delete this skill?` : [author(m), templateType(m), m.version && `v${m.version}`, m.license].filter(Boolean).join(" · ")}</span>
        {m.own ? ask ? <><button className="gh" onClick={() => setAsk(false)}>{$t`Keep`}</button><button className="gh dangerBtn_" autoFocus onClick={remove}>{$t`Delete`}</button></>
          : <><button className="gh" onClick={() => setAsk(true)}>{$t`Delete`}</button>{canShare && <button className="sub" disabled={!hasDemo} data-tip={hasDemo ? undefined : $t`Draw demo pictures first, so people can see what it makes`} onClick={() => setSharing(true)}>{$t`Share`}</button>}<button className="sub" onClick={edit}>{$t`Edit`}</button></>
          : <button className="sub" disabled={busy} onClick={copy}>{$t`Save to Yours`}</button>}
        {!ask && <button className="gh" data-tip={$t`A folder you can send to someone. Your reference videos stay here`} onClick={save}>{$t`Save as folder`}</button>}
        {!ask && <button className="primary" onClick={() => (m.fields?.length ? useFillInTemplate(m.slug) : useTemplate(m.name))}>{$t`Use this skill`}</button>}
      </footer>
      {sharing && <ShareTemplate m={m} done={() => setSharing(false)} />}
    </article>
  )
}
