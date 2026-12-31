import { lacksTools } from "@/lib/has-agent"
import { exportVideo, saveCopy } from "@/lib/export-video"
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type Ref } from "react"
import { loadClips } from "@/lib/footage"
import { mmss } from "@/lib/format"
import { C, animate, N, leave } from "@/lib/motion"
import { foldPanel, relayout } from "@/lib/panels"
import { hasChat, hasTimeline, patch, go, read, shownView, work, useStore, goHome, view } from "@/lib/store"
import { ProjectBox } from "./project-box"
import { setTheme } from "@/lib/theme"
import { UpdateNotice } from "./update-notice"
import { Working } from "./working"
import { SaveTemplate } from "./save-template"
import type { Project, Video, VideoBrief } from "@/lib/types"
import { hasAgent } from "@/lib/has-agent"
import { hideChat, useChatHidden } from "./floating-chat"
import { ProjectMenu, VideoMenu } from "./video-menu"
import { Icon } from "./icon"
import { Pick, LeadText } from "./pick"
import { List } from "./common"
import { Logo } from "./logo"
import { hasVisuals } from "@/lib/video-kind"
import { $t, EN } from "@/lib/i18n"

const Condition = ({ p }: { p: VideoBrief }) =>
  p.error && !p.needs_user ? <span className="again" role="img" aria-label={$t`Stopped halfway`} title={$t`Stopped halfway. Open it or right-click to retry`}><Icon n="renew" /></span> : p.waiting || p.error ? <><i className="cd" />{$t`Your turn`}</> : p.running ? <>{$t`Working`}</> : <>{p.duration && p.done ? mmss(p.duration) : p.by_hand ? $t`Empty` : $t`Stop`}</>

/** Class on body: CSS relies on it to change the whole page grid. In Studio the sidebar is a slide-out sheet, so it always has full text and never shrinks to icons. */
export function useBodyClass() {
  const narrow = useStore((s) => s.narrow), drawer = useStore((s) => s.drawer), studio = useStore((s) => !!s.id && shownView(s) === "studio")
  useLayoutEffect(() => { const c = document.body.classList; c.toggle("rail", narrow && !studio); c.toggle("open", drawer); c.toggle("studio", studio) }, [narrow, drawer, studio])
  useLayoutEffect(() => { if (studio) relayout("scenes") }, [studio]) // the free space can only be measured once the Studio grid has just turned on
}

const ProjectRow = ({ d, n, narrow, now, ref }: { d: Project; n: number; narrow: boolean; now?: "page" | "true"; ref?: Ref<HTMLElement> }) => (
  <ProjectMenu d={d}><button ref={ref as Ref<HTMLButtonElement>} data-tip={d.name} data-is_cut="" aria-label={narrow ? d.name : undefined} aria-current={now} onClick={() => go("project/" + d.id)}><LeadText name={d.name} /><span>{d.name}</span><small>{n}</small></button></ProjectMenu>
)
const VideoMenuRow = ({ p, narrow, now, ref }: { p: VideoBrief; narrow: boolean; now: boolean; ref?: Ref<HTMLElement> }) => (
  <VideoMenu p={p}><button ref={ref as Ref<HTMLButtonElement>} data-tip={p.name} data-is_cut="" aria-label={narrow ? p.name : undefined} aria-current={now ? "page" : undefined} onClick={() => go("v/" + p.id)}>
    {p.picture ? <img src={`/p/${p.id}/shots/${p.picture}?${p.version}`} alt="" /> : <i className="no" />}
    <span>{p.name}</span><small><Condition p={p} /></small>
  </button></VideoMenu>
)

export function Sidebar() {
  const DS = useStore((s) => s.ds), openProject = useStore((s) => s.openProject), projectList = useStore((s) => s.projectList), ds = useMemo(() => (openProject ? DS.filter((p) => p.project === openProject) : DS), [DS, openProject]), [created, setCreating] = useState(false), id = useStore((s) => s.id), page = useStore((s) => s.page), missing = useStore((s) => lacksTools(s.settings)), narrow = useStore((s) => s.narrow), clips = useStore((s) => s.clips.length)
  useEffect(() => { void loadClips() }, [])
  return (
    <aside id="side">
      <div className="sideTop_" data-tauri-drag-region><button className="gh sq" data-tip={$t`Collapse sidebar`} aria-label={$t`Collapse sidebar`} onClick={toggleSidebar}><Icon n="board" /></button></div>
      <Logo />
      <nav id="nav" aria-label={$t`Screens`}>
        <button data-tip={$t`New video`} data-is_cut="" aria-label={narrow ? $t`New video` : undefined} aria-current={!id && page === "start" ? "page" : undefined} onClick={goHome}><Icon n="plus" /><span>{$t`New video`}</span></button>
        <button data-tip={$t`Skills`} data-is_cut="" aria-label={narrow ? $t`Skills` : undefined} aria-current={!id && page === "store" ? "page" : undefined} onClick={() => { patch({ openTemplate: null }); go("templates") }}><Icon n="grid" /><span>{$t`Skills`}</span></button>
        <button data-tip="Footage" data-is_cut="" aria-label={narrow ? "Footage" : undefined} aria-current={!id && page === "footage" ? "page" : undefined} onClick={() => go("footage")}><Icon n="open" /><span>Footage</span>{clips > 0 && <small>{clips}</small>}</button>
        <div className="navHead_"><h2>{EN ? "Projects" : "Project"}</h2><button data-tip={$t`New project`} aria-label={$t`New project`} onClick={() => setCreating(true)}><Icon n="plus" /></button></div>
        <button data-tip={$t`All videos`} data-is_cut="" aria-label={narrow ? $t`All videos` : undefined} aria-current={!id && !openProject && page === "library" ? "page" : undefined} onClick={() => go("video")}><Icon n="shortcut" /><span>{$t`All videos`}</span><small>{DS.length}</small></button>
        <List ds={projectList} lock={(d) => d.id} go={leave}>
          {(d) => <ProjectRow d={d} n={DS.filter((p) => p.project === d.id).length} narrow={narrow} now={d.id === openProject ? (!id && page === "library" ? "page" : "true") : undefined} />}
        </List>
        {created && <ProjectBox done={() => setCreating(false)} />}
        {DS.length > 0 && <h2>{EN ? "Videos" : "Video"}</h2>}
        {DS.length > 0 && !ds.length && <p className="navEmpty_">{$t`No videos in this project yet`}</p>}
        <List ds={ds} lock={(p) => p.id} go={leave}>
          {(p) => <VideoMenuRow p={p} narrow={narrow} now={p.id === id} />}
        </List>
      </nav>
      <UpdateNotice />
      <button className="cdat" data-tip={$t`Settings`} data-is_cut="" aria-label={narrow ? $t`Settings` : undefined} aria-current={!id && page === "settings" ? "page" : undefined} onClick={() => go("settings")}><Icon n="settings" /><span>{$t`Settings`}</span>{missing && <i className="cd" title={$t`Some things still need installing`} />}</button>
    </aside>
  )
}

function ThemeSwitch() {
  const r = useRef<HTMLButtonElement>(null)
  const change = () => {
    setTheme(document.documentElement.classList.contains("dark") ? "light" : "dark")
    animate(r.current?.firstElementChild, [{ transform: "rotate(-60deg)" }, { transform: "none" }], { duration: N.glide, easing: C.glide })
  }
  return <button className="gh sq" id="templates" ref={r} data-tip={$t`Switch light or dark`} aria-label={$t`Switch light or dark`} onClick={change}><Icon n="lift" /></button>
}

/** Which project this video belongs to. Changing it only rearranges, it does not redo the video. */
function ProjectPicker({ openProject }: { openProject: string | null }) {
  const L = useStore((s) => s.projectList), DS = useStore((s) => s.ds), [created, setCreating] = useState(false), signed_in = (i: string) => void work("project", { project: i || null })
  const count = (i: string) => $t`${DS.filter((p) => p.project === i).length} video(s)`
  return <span className="projectPick_">
    <Pick drawer name={$t`Project for this video`} v={openProject ?? ""} change={(i) => (i === "+" ? setCreating(true) : signed_in(i))} ds={[
      { value: "", label: $t`No project|yet`, icon: <Icon n="open" /> },
      ...L.map((d) => ({ value: d.id, label: d.name, description: count(d.id), icon: <LeadText name={d.name} /> })),
      { value: "+", label: $t`New project`, icon: <Icon n="plus" />, group: $t`New` },
    ]} /><i aria-hidden="true">/</i>
    {created && <ProjectBox done={() => setCreating(false)} after={signed_in} />}
  </span>
}

const toggleSidebar = () => { const s = read(); if (innerWidth < 761 || (s.id && shownView(s) === "studio")) patch({ drawer: !s.drawer }); else foldPanel("sidebar") }

/** Puts the agent away in Studio, or brings it back. A dot says that it waits for an answer. */
function AgentSwitch({ p }: { p: Video }) {
  const hidden = useChatHidden(), asks = hidden && (!!p.request || !!p.waiting || !!p.needs_user), name = hidden ? $t`Show the agent` : $t`Hide the agent`
  return <button type="button" className="gh sq agentSwitch_" data-asks={asks || undefined} data-tip={asks ? $t`The agent needs an answer` : name} aria-label={asks ? `${name}. ${$t`The agent needs an answer`}` : name} aria-pressed={!hidden} onClick={() => hideChat(!hidden)}><Icon n="chat" /></button>
}

export function TopBar() {
  const p = useStore((s) => s.p), id = useStore((s) => s.id), w = useStore((s) => s.view), [saveOpen, setSaveOpen] = useState(false), chat = useStore(hasChat), agent = useStore((s) => hasAgent(s.settings))
  const canExport = p && (hasTimeline(p) ? !!p.timeline?.items?.some((x) => x.track === "main") : p.by_hand ? hasVisuals(p) : p.steps.check?.st === "done")
  const exportLabel = $t`Export video`, exported = !!p?.mp4 && p.steps.export.st === "done" // after any later edit, the export step goes back to not done
  return (
    <div id="top" data-tauri-drag-region>
      <div data-tauri-drag-region>
        <button className="gh sq" id="sidebar" data-tip={$t`Video list`} aria-label={$t`Collapse sidebar`} onClick={toggleSidebar}><Icon n="board" /></button>
        {id && w === "studio" && <button className="gh sq" data-tip={$t`Settings`} aria-label={$t`Settings`} onClick={() => go("settings")}><Icon n="settings" /></button>}
        {id && chat && <div className="seg vsw" data-tip={$t`Switch view`} data-shortcut="Tab" role="group" aria-label={$t`View|mode`}>
          <button data-w="chat" aria-pressed={w === "chat"} aria-label="Chat" onClick={() => view("chat")}>Chat</button>
          <button data-w="studio" aria-pressed={w === "studio"} aria-label="Studio" onClick={() => view("studio")}>Studio</button>
        </div>}
        {p && <ProjectPicker openProject={p.project ?? null} />}
        <b className="crumb" data-tauri-drag-region>{p?.name}</b>
      </div>
      <div data-tauri-drag-region>
        <Working />
        {p && w === "studio" && chat && agent && !p.fill_in_skill && <AgentSwitch p={p} />}
        <ThemeSwitch />
        {p && !p.by_hand && p.steps.check?.st === "done" && !!p.scenes?.length && <button className="gh sq" id="save" data-tip={p.review ? $t`Keep or discard the edit first` : $t`Save as skill`} aria-label={$t`Save as skill`} disabled={p.running || !!p.review} onClick={() => setSaveOpen(true)}><Icon n="templates" /></button>}
        {p && exported && <><button className="gh sq" data-tip={$t`Save a copy`} aria-label={$t`Save a copy`} onClick={() => void saveCopy(p)}><Icon n="export" /></button><button className="gh sq" data-tip={$t`Show in Finder`} aria-label={$t`Show in Finder`} onClick={() => void work("reveal_video")}><Icon n="open" /></button><button className="primary" id="export" aria-label={$t`Open video`} onClick={() => void work("open_video")}><Icon n="play" /><span>{$t`Open video`}</span></button></>}
        {p && !exported && <button className="primary" id="export" aria-label={exportLabel} disabled={p.running || !canExport} onClick={() => void exportVideo(p)}><Icon n="export" /><span>{exportLabel}</span></button>}
        {saveOpen && p && <SaveTemplate p={p} done={() => setSaveOpen(false)} />}
      </div>
    </div>
  )
}
